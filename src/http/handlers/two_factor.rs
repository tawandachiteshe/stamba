use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};
use laravel_two_factor::{RecoveryCodes, Secret, TwoFactor};

use crate::models::{AuditAction, AuditLog, User};

/// Recovery codes issued when two-step sign-in is turned on (HANDOFF §1).
const RECOVERY_CODE_COUNT: usize = 8;

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmTwoFactor {
    #[validate(required)]
    code: String,
}

/// A current code from the app, asked before two-step sign-in is changed, so a session left open
/// on someone's computer can't switch it off.
#[laravel::input]
#[validate(authenticated)]
pub struct CurrentCode {
    #[validate(required)]
    code: String,
}

impl CurrentCode {
    pub(crate) fn code(&self) -> &str {
        &self.code
    }
}

pub async fn show(Authenticated(mut user): Authenticated<User>, two_factor: TwoFactor) -> laravel::Result<Page> {
    if user.has_two_factor() {
        let codes_left = user.two_factor_recovery_codes.as_deref().map_or(0, Vec::len);
        return Ok(inertia::render(
            "Settings/TwoFactor",
            props! {
                enabled => true,
                required => user.is_admin(),
                recoveryCodesLeft => codes_left,
                recoveryCodesTotal => RECOVERY_CODE_COUNT,
            },
        ));
    }

    let secret = pending_secret(&mut user, &two_factor).await?;

    Ok(inertia::render(
        "Settings/TwoFactor",
        props! {
            enabled => false,
            required => user.is_admin(),
            qrCodeSvg => two_factor.qr_code_svg(&secret, &user.email)?,
            setupKey => group_in_fours(&secret.to_base32()),
        },
    ))
}

pub async fn store(
    Authenticated(mut user): Authenticated<User>,
    two_factor: TwoFactor,
    Valid(form): Valid<ConfirmTwoFactor>,
) -> laravel::Result<Redirect> {
    if user.has_two_factor() {
        return Ok(redirect!(show));
    }
    let Some(secret) = user.two_factor_secret.as_deref() else {
        return Ok(redirect!(show));
    };
    let secret: Secret = secret.parse()?;

    if let Err(too_many) = two_factor.attempt(&user.id.to_string()).await? {
        let seconds = too_many.retry_after().as_secs().max(1);
        invalid!(code => format!("Too many tries. Try again in {seconds} seconds."));
    }

    if !two_factor
        .verify_once(&secret, &form.code, &user.id.to_string())
        .await?
    {
        invalid!(code => "That code didn't work. Check the app shows a code for Stamba and try the newest one.");
    }

    update!(user {
        two_factor_confirmed_at: laravel::now()
    })
    .await?;
    issue_recovery_codes(&mut user).await?;
    Ok(redirect!(show))
}

/// Turns two-step sign-in off. An admin is sent straight back to set it up, which is how they
/// move it to a new phone.
pub async fn destroy(
    Authenticated(mut user): Authenticated<User>,
    two_factor: TwoFactor,
    input: ValidRequest<CurrentCode>,
) -> laravel::Result<Redirect> {
    let (form, request) = input.into_parts();
    confirm_current_code(&user, &two_factor, form.code()).await?;
    let email = user.email.clone();
    db::transaction(async |_tx| {
        clear(&mut user).await?;
        AuditLog::record(AuditAction::TwoFactorTurnedOff, &email, None, &user, request.ip()).await?;
        Ok(())
    })
    .await?;
    let toast = if user.is_admin() {
        "Two-step sign-in is off. Scan the new code with the app on your new phone."
    } else {
        "Two-step sign-in is off. Sign-in now asks only for your password."
    };
    inertia::flash("toast", toast)?;
    Ok(redirect!(show))
}

/// Fails with a form error unless `code` is the app's current code for `user`.
pub(crate) async fn confirm_current_code(user: &User, two_factor: &TwoFactor, code: &str) -> laravel::Result<()> {
    let Some(secret) = user.two_factor_secret.as_deref() else {
        invalid!(code => "Two-step sign-in isn't on.");
    };
    let secret: Secret = secret.parse()?;
    if let Err(too_many) = two_factor.attempt(&user.id.to_string()).await? {
        let seconds = too_many.retry_after().as_secs().max(1);
        invalid!(code => format!("Too many tries. Try again in {seconds} seconds."));
    }
    if !two_factor.verify_once(&secret, code, &user.id.to_string()).await? {
        invalid!(code => "That code didn't work. Use the newest code the app shows for Stamba.");
    }
    Ok(())
}

/// Forgets the secret and recovery codes, so the next setup starts with a new QR code.
pub(crate) async fn clear(user: &mut User) -> laravel::Result<()> {
    update!(user {
        two_factor_secret: None::<String>,
        two_factor_recovery_codes: None::<Vec<String>>,
        two_factor_confirmed_at: None::<laravel::time::Timestamp>,
    })
    .await?;
    Ok(())
}

/// New recovery codes, replacing any old ones, flashed to be shown once.
pub(crate) async fn issue_recovery_codes(user: &mut User) -> laravel::Result<()> {
    let codes = RecoveryCodes::generate(RECOVERY_CODE_COUNT);
    update!(user {
        two_factor_recovery_codes: codes.clone()
    })
    .await?;

    inertia::flash("recoveryCodes", codes)?;
    Ok(())
}

/// The unconfirmed secret, made on first visit and kept until confirmed, so a reload shows the same QR code.
async fn pending_secret(user: &mut User, two_factor: &TwoFactor) -> laravel::Result<Secret> {
    if let Some(secret) = user.two_factor_secret.as_deref() {
        return Ok(secret.parse()?);
    }

    let secret = two_factor.generate_secret()?;
    update!(user {
        two_factor_secret: secret.to_base32()
    })
    .await?;

    Ok(secret)
}

fn group_in_fours(key: &str) -> String {
    key.as_bytes()
        .chunks(4)
        .map(|chunk| String::from_utf8_lossy(chunk))
        .collect::<Vec<_>>()
        .join(" ")
}

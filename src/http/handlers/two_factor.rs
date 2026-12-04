use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;
use laravel_two_factor::{RecoveryCodes, Secret, TwoFactor};

use crate::models::User;

/// Recovery codes issued when two-step sign-in is turned on (HANDOFF §1).
const RECOVERY_CODE_COUNT: usize = 8;

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmTwoFactor {
    #[validate(required)]
    code: String,
}

pub async fn show(Authenticated(mut user): Authenticated<User>, two_factor: TwoFactor) -> laravel::Result<Page> {
    if user.has_two_factor() {
        return Ok(inertia::render(
            "Settings/TwoFactor",
            props! { enabled => true, required => user.is_admin() },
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

    let codes = RecoveryCodes::generate(RECOVERY_CODE_COUNT);
    update!(user {
        two_factor_confirmed_at: laravel::now(),
        two_factor_recovery_codes: codes.clone(),
    })
    .await?;

    inertia::flash("recoveryCodes", codes)?;

    Ok(redirect!(show))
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

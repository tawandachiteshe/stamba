use laravel::auth::Auth;
use laravel::inertia::{self, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;
use laravel_two_factor::{RecoveryCodes, Secret, TwoFactor};

use crate::http::handlers::{overview, session};
use crate::models::User;

/// Who passed the password step and still owes a code. Never a signed-in user until then.
const PENDING_USER: &str = "two_factor_login.user_id";
const PENDING_REMEMBER: &str = "two_factor_login.remember";

#[laravel::input]
#[validate(anyone)]
pub struct Challenge {
    #[validate(required_without(recovery_code))]
    code: Option<String>,
    #[validate(required_without(code))]
    recovery_code: Option<String>,
}

pub fn remember_pending_login(session: &Session, user: &User, remember: bool) {
    session.put(PENDING_USER, user.id);
    session.put(PENDING_REMEMBER, remember);
}

pub async fn create(session: Session) -> laravel::Result<Response> {
    if pending_user(&session).await?.is_none() {
        return Ok(redirect!(session::create).into_response());
    }

    Ok(inertia::render("Auth/TwoFactorChallenge", props! {}).into_response())
}

pub async fn store(
    auth: Auth<User>,
    session: Session,
    two_factor: TwoFactor,
    Valid(form): Valid<Challenge>,
) -> laravel::Result<Redirect> {
    let Some(mut user) = pending_user(&session).await? else {
        return Ok(redirect!(session::create));
    };
    let using_recovery_code = form.recovery_code.is_some();

    if let Err(too_many) = two_factor.attempt(&user.id.to_string()).await? {
        let message = format!(
            "Too many tries. Try again in {} seconds.",
            too_many.retry_after().as_secs().max(1)
        );
        if using_recovery_code {
            invalid!(recovery_code => message);
        }
        invalid!(code => message);
    }

    let passed = match (&form.code, &form.recovery_code) {
        (_, Some(recovery_code)) => redeem_recovery_code(&mut user, recovery_code).await?,
        (Some(code), None) => verify_code(&two_factor, &user, code).await?,
        (None, None) => false,
    };

    if !passed && using_recovery_code {
        invalid!(recovery_code => "That recovery code didn't work. Each code works once.");
    }
    if !passed {
        invalid!(code => "That code didn't work. Codes change every 30 seconds; check your phone's clock is set automatically.");
    }

    let remember = session.get::<bool>(PENDING_REMEMBER).unwrap_or(false);
    session.forget(PENDING_USER);
    session.forget(PENDING_REMEMBER);

    auth.login(&user).remember(remember).await?;

    Ok(Redirect::intended(overview::show, ()))
}

async fn pending_user(session: &Session) -> laravel::Result<Option<User>> {
    let Some(id) = session.get::<u64>(PENDING_USER) else {
        return Ok(None);
    };

    Ok(User::find(id).await?.filter(User::has_two_factor))
}

async fn verify_code(two_factor: &TwoFactor, user: &User, code: &str) -> laravel::Result<bool> {
    let Some(secret) = user.two_factor_secret.as_deref() else {
        return Ok(false);
    };
    let secret: Secret = secret.parse()?;

    two_factor.verify_once(&secret, code, &user.id.to_string()).await
}

async fn redeem_recovery_code(user: &mut User, code: &str) -> laravel::Result<bool> {
    let Some(mut codes) = user.two_factor_recovery_codes.as_deref().cloned() else {
        return Ok(false);
    };

    if !RecoveryCodes::redeem(&mut codes, code) {
        return Ok(false);
    }

    update!(user {
        two_factor_recovery_codes: codes
    })
    .await?;

    Ok(true)
}

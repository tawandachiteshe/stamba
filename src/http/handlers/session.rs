use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{ValidRequest, invalid};

use crate::http::handlers::{overview, two_factor_challenge};
use crate::models::User;

/// Wrong passwords allowed per email and IP before sign-in pauses for a minute (HANDOFF §3).
const LOGIN_ATTEMPTS_PER_MINUTE: u32 = 5;

#[laravel::input]
#[validate(anyone)]
pub struct Login {
    #[transform(lowercase)]
    #[validate(required, email)]
    email: String,
    #[validate(required)]
    password: Password,
    #[serde(default)]
    remember: bool,
}

#[laravel::auth::page(login)]
pub async fn create() -> Page {
    inertia::render("Auth/Login", props! {})
}

pub async fn store(auth: Auth<User>, login: ValidRequest<Login>) -> laravel::Result<Redirect> {
    let limit = Limit::per_minute(LOGIN_ATTEMPTS_PER_MINUTE);
    let key = format!("login:{}|{}", login.email, login.request().ip());

    let quota = match rate_limit::check(&key, limit).await? {
        Ok(quota) => quota,
        Err(too_many) => {
            let seconds = too_many.retry_after().as_secs().max(1);
            invalid!(email => format!("Too many wrong passwords. Try again in {seconds} seconds."));
        }
    };

    let Some(user) = auth.validate(&login.email, &login.password).await? else {
        rate_limit::hit(&key, limit).await?;
        invalid!(email => wrong_password_message(quota.remaining().saturating_sub(1)));
    };

    rate_limit::clear(&key).await?;

    if user.has_two_factor() {
        two_factor_challenge::remember_pending_login(login.request().session()?, &user, login.remember);

        return Ok(redirect!(two_factor_challenge::create));
    }

    auth.login(&user).remember(login.remember).await?;

    Ok(Redirect::intended(overview::show, ()))
}

pub async fn destroy(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;

    inertia.clear_history();

    Ok(redirect!(create))
}

fn wrong_password_message(tries_left: u32) -> String {
    match tries_left {
        0 => "That email and password don't match. Sign-in is paused for a minute.".to_owned(),
        1 => "That email and password don't match. 1 try left before a 1-minute pause.".to_owned(),
        n => format!("That email and password don't match. {n} tries left before a 1-minute pause."),
    }
}

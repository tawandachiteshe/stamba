use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use crate::http::handlers::overview;
use crate::invitations::{self, MIN_PASSWORD_LENGTH, VALID_DAYS};
use crate::models::User;

/// The invited person behind a link, if it is still good.
async fn invited(token: &str) -> laravel::Result<Option<User>> {
    let Some(user) = User::query()
        .filter(User::invitation_token.eq(invitations::digest(token)))
        .first()
        .await?
    else {
        return Ok(None);
    };
    let fresh_after = laravel::now().minus(VALID_DAYS.days()).timestamp();
    Ok(user.invited_at.is_some_and(|at| at > fresh_after).then_some(user))
}

/// "Choose your password", or why the link no longer works.
pub async fn show(Params(token): Params<String>) -> laravel::Result<Page> {
    let user = invited(&token).await?;
    Ok(inertia::render(
        "Auth/Invitation",
        props! {
            valid => user.is_some(),
            name => user.as_ref().map(|user| user.name.clone()),
            email => user.as_ref().map(|user| user.email.clone()),
            admin => user.as_ref().is_some_and(User::is_admin),
            minLength => MIN_PASSWORD_LENGTH,
        },
    ))
}

#[laravel::input]
#[validate(anyone)]
pub struct Acceptance {
    // 12, as `invitations::MIN_PASSWORD_LENGTH`, which the page shows.
    #[validate(required, password(min = 12), max_length(200), confirmed)]
    password: Password,
}

/// Sets their password, ends the link, and signs them in. Admins go on to two-step setup.
pub async fn store(
    auth: Auth<User>,
    Params(token): Params<String>,
    input: ValidRequest<Acceptance>,
) -> laravel::Result<Redirect> {
    let Some(mut user) = invited(&token).await? else {
        return Err(laravel::abort(410));
    };
    let (form, _request) = input.into_parts();
    update!(user {
        password: form.password.as_str(),
        invitation_token: None::<String>,
        email_verified_at: Some(laravel::now()),
        last_active_at: Some(laravel::now()),
    })
    .await?;
    auth.login(&user).await?;
    Ok(redirect!(overview::show))
}

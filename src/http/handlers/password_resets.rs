//! "Forgot password?" from the sign-in page. A reset never signs anyone in: they sign in
//! afterwards, so two-step sign-in still applies.

use std::time::Duration;

use laravel::auth::Passwords;
use laravel::config::Section;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::task;

use crate::config::mailserver::{DashboardMailbox, MailServer};
use crate::invitations::MIN_PASSWORD_LENGTH;
use crate::models::User;
use crate::password_resets::{ResetEmail, VALID_MINUTES};
use crate::submission::{self, Envelope};

/// For each step of handing the email to the mail server.
const SUBMIT_TIMEOUT: Duration = Duration::from_secs(15);

/// Said whether or not the address has a login, so the page never reveals which.
const SENT: &str = "If that address has a login here, a reset link is on its way. It works for 60 minutes.";

#[laravel::input]
#[validate(anyone)]
pub struct ForgotPassword {
    #[validate(required, email, max_length(255))]
    email: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct NewPassword {
    #[validate(required)]
    token: String,
    #[validate(required, email)]
    email: String,
    #[validate(required, password(min = 12), max_length(200), confirmed)]
    password: Password,
}

#[laravel::query]
pub struct ResetLink {
    #[default]
    email: String,
}

pub async fn create(dashboard: Section<DashboardMailbox>) -> Page {
    inertia::render(
        "Auth/ForgotPassword",
        props! { canEmail => dashboard.credentials().is_some() },
    )
}

pub async fn store(
    passwords: Passwords<User>,
    dashboard: Section<DashboardMailbox>,
    server: Section<MailServer>,
    Valid(form): Valid<ForgotPassword>,
) -> laravel::Result<Redirect> {
    let Some((login, password)) = dashboard.credentials() else {
        return Ok(Redirect::back());
    };
    let (login, password) = (login.to_owned(), password.to_owned());
    let email = form.email.trim().to_lowercase();
    passwords
        .send_reset_link_with(&email, async |user, token| {
            let link = route!(show, token = &token, email = &email)?;
            let message = ResetEmail {
                to: user.email.clone(),
                name: user.name.clone(),
                from: login.clone(),
                server: server.hostname.clone(),
            };
            let body = message.to_bytes(&link)?;
            let submit_to = server.submission(SUBMIT_TIMEOUT);
            // After the response, so a known address answers as fast as an unknown one.
            task::background(async move {
                let envelope = Envelope {
                    from: &login,
                    to: vec![message.to.as_str()],
                };
                submission::submit_raw(&submit_to, &login, &password, &envelope, &body)
                    .await
                    .map_err(|error| laravel::Error::msg(error.to_string()))?;
                Ok(())
            })?;
            Ok(())
        })
        .await?;
    Ok(Redirect::back().with("status", SENT))
}

#[laravel::auth::page(reset_password)]
pub async fn show(
    passwords: Passwords<User>,
    Params(token): Params<String>,
    Query(ResetLink { email }): Query<ResetLink>,
) -> laravel::Result<Page> {
    let valid = passwords.validate(&email, &token).await?.is_some();
    Ok(inertia::render(
        "Auth/ResetPassword",
        props! {
            valid => valid,
            token => token,
            email => email,
            minLength => MIN_PASSWORD_LENGTH,
            validMinutes => VALID_MINUTES,
        },
    ))
}

pub async fn update(passwords: Passwords<User>, Valid(form): Valid<NewPassword>) -> laravel::Result<Redirect> {
    let mut user = passwords.reset(&form.email, &form.token, &form.password).await?;
    if user.is_invited() {
        // They chose a password, so any invitation link left over is done with.
        update!(user {
            invitation_token: None::<String>
        })
        .await?;
    }
    Ok(redirect!(super::session::create).with("status", "Password changed. Sign in with it now."))
}

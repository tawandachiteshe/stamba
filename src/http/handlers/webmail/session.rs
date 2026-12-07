use laravel::inertia::{self, Inertia, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{ValidRequest, invalid};

use crate::mailserver::Address;
use crate::mailserver::crypt::Password;
use crate::webmail::Login;
use crate::webmail::imap::{MailStore, StoreError};

/// Wrong passwords before sign-in pauses. The mail server's own guard can't help here: it sees
/// every webmail sign-in coming from Stamba. No limit per IP alone: behind Cloudflare many people
/// can share one, and a stranger's guesses would lock them all out.
const PER_MAILBOX_AND_IP: u32 = 5;
/// High enough that a stranger can't easily lock the owner out.
const PER_MAILBOX: u32 = 100;

#[laravel::input]
#[validate(anyone)]
pub struct SignIn {
    #[transform(lowercase)]
    #[validate(required, email)]
    email: String,
    #[validate(required, max_length(128))]
    password: String,
}

pub async fn create(session: Session) -> Response {
    if Login::from_session(&session).is_some() {
        return Redirect::to("/").into_response();
    }
    inertia::render("Webmail/Login", props! {}).into_response()
}

pub async fn store(mail: Inject<dyn MailStore>, form: ValidRequest<SignIn>) -> laravel::Result<Redirect> {
    let Ok(address) = form.email.parse::<Address>() else {
        invalid!(email => "That isn't an email address.");
    };
    let ip = form.request().ip();
    let limits = [
        (format!("webmail:{address}|{ip}"), Limit::per_minute(PER_MAILBOX_AND_IP)),
        (format!("webmail-mailbox:{address}"), Limit::per_hour(PER_MAILBOX)),
    ];
    for (key, limit) in &limits {
        if let Err(too_many) = rate_limit::check(key, *limit).await? {
            let minutes = too_many.retry_after().as_secs().div_ceil(60).max(1);
            invalid!(email => format!("Too many wrong passwords. Try again in {minutes} min."));
        }
    }

    let login = Login {
        address,
        password: Password::new(form.password.as_str()),
    };
    match mail.sign_in(&login).await {
        Ok(()) => {}
        Err(StoreError::WrongPassword) => {
            for (key, limit) in &limits {
                rate_limit::hit(key, *limit).await?;
            }
            invalid!(email => "That email and password don't match.");
        }
        Err(error) => {
            tracing::warn!(%error, "webmail sign-in got no answer");
            invalid!(email => "The mail server isn't answering. Try again in a minute.");
        }
    }
    rate_limit::clear(&limits[0].0).await?;

    let session = form.request().session()?;
    session.regenerate()?;
    login.remember(session)?;
    Ok(Redirect::to("/"))
}

pub async fn destroy(session: Session, inertia: Inertia) -> laravel::Result<Redirect> {
    session.invalidate()?;
    inertia.clear_history();
    Ok(Redirect::to("/login"))
}

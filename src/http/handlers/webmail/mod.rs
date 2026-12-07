//! The webmail pages, at `WEBMAIL_HOST` only.

pub mod attachments;
pub mod bodies;
pub mod letters;
pub mod messages;
pub mod session;

use laravel::http::{Next, Request, middleware};
use laravel::prelude::*;

use crate::webmail::Login;
use crate::webmail::imap::StoreError;

/// The folder a message is in. A query rather than a path: folder names can hold a slash.
#[laravel::query]
pub struct InFolder {
    folder: Option<String>,
    page: Option<u32>,
}

impl InFolder {
    fn name(&self) -> &str {
        self.folder
            .as_deref()
            .filter(|name| !name.is_empty())
            .unwrap_or("INBOX")
    }
}

#[middleware]
pub async fn require_mailbox(session: Session, request: Request, next: Next) -> Response {
    if Login::from_session(&session).is_none() {
        return Redirect::to("/login").into_response();
    }
    next.run(request).await
}

fn signed_in(session: &Session) -> laravel::Result<Login> {
    Login::from_session(session).ok_or_else(|| laravel::abort(401))
}

/// What to answer when the mail server didn't: a password changed since sign-in means signing
/// in again.
fn failed(session: &Session, error: &StoreError) -> laravel::Result<Response> {
    match error {
        StoreError::WrongPassword => {
            session.invalidate()?;
            session.flash("status", "Your mailbox password changed. Sign in again.");
            Ok(Redirect::to("/login").into_response())
        }
        StoreError::NoSuchFolder => Err(laravel::abort(404)),
        StoreError::Unreachable(_) => {
            tracing::warn!(%error, "webmail got no answer");
            Err(laravel::abort(503))
        }
    }
}

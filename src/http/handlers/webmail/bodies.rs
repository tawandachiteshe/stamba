use laravel::prelude::*;

use super::{failed, signed_in};
use crate::webmail::imap::MailStore;
use crate::webmail::{html, message};

#[laravel::query]
pub struct Showing {
    folder: String,
    /// Load pictures from other servers.
    #[serde(default)]
    pictures: bool,
}

/// An email's HTML as a page of its own, for the sandboxed frame.
pub async fn show(
    session: Session,
    Params(uid): Params<u32>,
    Query(showing): Query<Showing>,
    mail: Inject<dyn MailStore>,
) -> laravel::Result<Response> {
    let login = signed_in(&session)?;
    let raw = match mail.raw(&login, &showing.folder, uid).await {
        Ok(Some(raw)) => raw,
        Ok(None) => return Err(laravel::abort(404)),
        Err(error) => return failed(&session, &error),
    };
    let cleaned = message::cleaned_html(&raw, showing.pictures).ok_or_else(|| laravel::abort(404))?;
    let policy = html::policy(showing.pictures);
    Ok(html::page(&cleaned.html).with_headers([
        ("content-type", "text/html; charset=utf-8"),
        ("content-security-policy", policy.as_str()),
        // `no-transform` keeps Cloudflare from rewriting the email.
        ("cache-control", "private, no-store, no-transform"),
        ("referrer-policy", "no-referrer"),
        ("x-content-type-options", "nosniff"),
    ]))
}

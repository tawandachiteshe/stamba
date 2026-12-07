use laravel::http::Download;
use laravel::prelude::*;

use super::{InFolder, failed, signed_in};
use crate::webmail::imap::MailStore;
use crate::webmail::message;

/// Always a download, never opened on this address: the sender chose what is in it.
pub async fn show(
    session: Session,
    Params((uid, index)): Params<(u32, usize)>,
    Query(place): Query<InFolder>,
    mail: Inject<dyn MailStore>,
) -> laravel::Result<Response> {
    let login = signed_in(&session)?;
    let raw = match mail.raw(&login, place.name(), uid).await {
        Ok(Some(raw)) => raw,
        Ok(None) => return Err(laravel::abort(404)),
        Err(error) => return failed(&session, &error),
    };
    let (name, contents) = message::attachment(&raw, index).ok_or_else(|| laravel::abort(404))?;
    Ok(Download::new(name, contents)
        .with_headers([
            ("cache-control", "private, no-store, no-transform"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

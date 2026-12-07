use laravel::inertia::{self, props};
use laravel::prelude::*;

use super::{InFolder, failed, signed_in};
use crate::webmail::imap::{MailStore, PAGE};
use crate::webmail::message;

pub async fn index(
    session: Session,
    Query(place): Query<InFolder>,
    mail: Inject<dyn MailStore>,
) -> laravel::Result<Response> {
    let login = signed_in(&session)?;
    let page = place.page.unwrap_or(1).max(1);
    let found = match mail.folder(&login, place.name(), page).await {
        Ok(found) => found,
        Err(error) => return failed(&session, &error),
    };
    Ok(inertia::render(
        "Webmail/Folder",
        props! {
            mailbox => login.address.to_string(),
            folders => found.folders,
            folder => place.name(),
            messages => found.messages,
            total => found.total,
            page => page,
            perPage => PAGE,
        },
    )
    .into_response())
}

pub async fn show(
    session: Session,
    Params(uid): Params<u32>,
    Query(place): Query<InFolder>,
    mail: Inject<dyn MailStore>,
) -> laravel::Result<Response> {
    let login = signed_in(&session)?;
    let (folders, raw) = match mail.open(&login, place.name(), uid).await {
        Ok(Some(found)) => found,
        Ok(None) => return Err(laravel::abort(404)),
        Err(error) => return failed(&session, &error),
    };
    Ok(inertia::render(
        "Webmail/Message",
        props! {
            mailbox => login.address.to_string(),
            folders => folders,
            folder => place.name(),
            page => place.page.unwrap_or(1),
            uid => uid,
            message => message::open(&raw),
        },
    )
    .into_response())
}

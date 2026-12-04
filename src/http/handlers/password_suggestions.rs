use laravel::prelude::*;
use serde::Serialize;

use crate::mailserver::crypt;

#[derive(Debug, Serialize)]
pub struct Suggestion {
    password: String,
}

/// A fresh passphrase for the New mailbox panel. Fetched as JSON rather than sent as a page prop,
/// so it never lands in the browser's page history; nothing is stored.
pub async fn store(_user: Authenticated<crate::models::User>) -> laravel::Result<Json<Suggestion>> {
    let password = crypt::passphrase()?;

    Ok(Json(Suggestion {
        password: password.expose().to_owned(),
    }))
}

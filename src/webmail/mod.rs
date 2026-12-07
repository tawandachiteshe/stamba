//! Webmail: people read their own mailbox in the browser, at `WEBMAIL_HOST`. They sign in with
//! the mailbox's own address and password, which the mail server checks; Stamba's accounts and
//! roles play no part. Nothing is copied: every page asks the mail server.

pub mod compose;
pub mod folders;
pub mod html;
pub mod imap;
pub mod message;

use laravel::session::Session;
use serde::{Deserialize, Serialize};

use crate::calendars::SealedPassword;
use crate::mailserver::Address;
use crate::mailserver::crypt::Password;

const SESSION_KEY: &str = "webmail";

/// A signed-in mailbox. The mail server asks for the password on every connection, so it has to
/// be kept; only in the session, sealed with the app key, and gone when the session ends.
#[derive(Debug, Clone)]
pub struct Login {
    pub address: Address,
    pub password: Password,
}

#[derive(Debug, Serialize, Deserialize)]
struct Stored {
    address: Address,
    password: SealedPassword,
}

impl Login {
    pub fn remember(&self, session: &Session) -> laravel::Result<()> {
        session.put(
            SESSION_KEY,
            Stored {
                address: self.address.clone(),
                password: SealedPassword::seal(&self.password)?,
            },
        );
        Ok(())
    }

    /// `None` when nobody is signed in, or `APP_KEY` changed since.
    #[must_use]
    pub fn from_session(session: &Session) -> Option<Self> {
        let stored: Stored = session.get(SESSION_KEY)?;
        Some(Self {
            address: stored.address,
            password: stored.password.open().ok()?,
        })
    }
}

//! Talks to Radicale as a mailbox's own user, to create the collections every mailbox starts
//! with. Radicale signs users in against Dovecot (`auth type = imap`), so the mailbox password
//! is the Radicale password and nothing is synced.

pub mod answers;
pub mod deleted;
pub mod ical;
pub mod invites;
pub mod profile;
pub mod profile_signing;
pub mod sharing;

use std::fmt;

use laravel::crypt;
use laravel::http::{Method, client};
use serde::{Deserialize, Serialize};

use crate::mailserver::Address;
use crate::mailserver::crypt::Password;

/// Radicale answers within milliseconds; anything slower is a network problem worth retrying.
const REQUEST_TIMEOUT_SECONDS: i64 = 10;

/// A collection a new mailbox gets (Mailboxes.dc.html: "Also created").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Collection {
    Personal,
    Contacts,
}

impl Collection {
    pub const ALL: [Self; 2] = [Self::Personal, Self::Contacts];

    #[must_use]
    pub fn path(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Contacts => "contacts",
        }
    }

    fn method(self) -> Method {
        let name: &[u8] = match self {
            Self::Personal => b"MKCALENDAR",
            Self::Contacts => b"MKCOL",
        };
        Method::from_bytes(name).expect("MKCALENDAR and MKCOL are valid method tokens")
    }

    /// The type Radicale stores for it, in `.Radicale.props`.
    fn tag(self) -> &'static str {
        match self {
            Self::Personal => "VCALENDAR",
            Self::Contacts => "VADDRESSBOOK",
        }
    }

    fn display_name(self) -> &'static str {
        match self {
            Self::Personal => "Personal",
            Self::Contacts => "Contacts",
        }
    }

    /// RFC 4791 §5.3.1 and RFC 5689 bodies; Radicale stores the display name and type from them.
    fn body(self) -> &'static str {
        match self {
            Self::Personal => concat!(
                r#"<?xml version="1.0" encoding="utf-8"?>"#,
                r#"<C:mkcalendar xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:set><D:prop>"#,
                r#"<D:displayname>Personal</D:displayname></D:prop></D:set></C:mkcalendar>"#,
            ),
            Self::Contacts => concat!(
                r#"<?xml version="1.0" encoding="utf-8"?>"#,
                r#"<D:mkcol xmlns:D="DAV:" xmlns:CR="urn:ietf:params:xml:ns:carddav"><D:set><D:prop>"#,
                r#"<D:resourcetype><D:collection/><CR:addressbook/></D:resourcetype>"#,
                r#"<D:displayname>Contacts</D:displayname></D:prop></D:set></D:mkcol>"#,
            ),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Made {
    Created,
    /// Radicale says the path is taken (409 or 405): a retried job, or the user made it first.
    AlreadyThere,
}

#[derive(Debug, thiserror::Error)]
pub enum DavError {
    /// Dovecot doesn't know the login yet: DMS loads new accounts a few seconds after the write.
    #[error("the calendar server does not accept the new login yet")]
    NotSignedIn,
    #[error("the calendar server could not be reached: {0}")]
    Unreachable(client::Error),
    #[error("the calendar server refused to create {collection} ({status})")]
    Refused { collection: &'static str, status: u16 },
}

/// Creates one collection as `login`. Safe to repeat.
pub async fn make(
    base_url: &str,
    login: &Address,
    password: &Password,
    collection: Collection,
) -> Result<Made, DavError> {
    let url = format!("{}/{login}/{}/", base_url.trim_end_matches('/'), collection.path());
    let response = client::request(collection.method(), url)
        .basic_auth(login.as_str(), password.expose())
        .body(collection.body(), "application/xml; charset=utf-8")
        .timeout(laravel::time::SignedDuration::from_secs(REQUEST_TIMEOUT_SECONDS))
        .await
        .map_err(DavError::Unreachable)?;
    match response.status().as_u16() {
        200..=299 => Ok(Made::Created),
        401 => Err(DavError::NotSignedIn),
        405 | 409 => Ok(Made::AlreadyThere),
        status => Err(DavError::Refused {
            collection: collection.path(),
            status,
        }),
    }
}

/// A mailbox password sealed with the app key, for the one job that needs it in plain text.
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SealedPassword(String);

impl SealedPassword {
    pub fn seal(password: &Password) -> laravel::Result<Self> {
        Ok(Self(crypt::encrypt_string(password.expose())?))
    }

    pub fn open(&self) -> laravel::Result<Password> {
        Ok(Password::new(crypt::decrypt_string(&self.0)?))
    }
}

impl fmt::Debug for SealedPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SealedPassword(<redacted>)")
    }
}

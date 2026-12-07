//! Reading a mailbox over IMAP, signed in as its owner. Each call connects, asks and signs out,
//! so nothing stays open between page views. Behind the [`MailStore`] contract so tests can swap
//! in a fake.

use std::time::Duration;

use async_imap::error::Error as ImapError;
use async_imap::types::{Flag, NameAttribute};
use async_imap::{Client, Session};
use async_trait::async_trait;
use futures_util::TryStreamExt;
use laravel::container::singleton;
use laravel::time::Timestamp;
use mail_send::smtp::tls::build_tls_connector;
use serde::Serialize;
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;

use super::Login;
use super::folders::{Folder, Kind};
use super::message::Summary;
use crate::config::mailserver::{MailServer, Webmail};

/// Messages on one page of a folder.
pub const PAGE: u32 = 50;
/// What [`Summary::parse`] reads.
pub const SUMMARY_FIELDS: &str = "FROM TO SUBJECT CONTENT-TYPE";
/// For a whole call, a large message included.
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the mail server refused the address or password")]
    WrongPassword,
    #[error("no such folder")]
    NoSuchFolder,
    #[error("couldn't reach the mail server: {0}")]
    Unreachable(String),
}

impl From<ImapError> for StoreError {
    fn from(error: ImapError) -> Self {
        Self::Unreachable(error.to_string())
    }
}

#[derive(Debug, Clone)]
pub struct FolderPage {
    pub folders: Vec<Folder>,
    /// Newest first.
    pub messages: Vec<Summary>,
    pub total: u32,
}

/// A message's place in the mailbox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Place {
    pub folder: String,
    pub uid: u32,
}

#[async_trait]
pub trait MailStore: Send + Sync {
    /// Whether the mail server accepts the address and password.
    async fn sign_in(&self, login: &Login) -> Result<(), StoreError>;

    async fn folders(&self, login: &Login) -> Result<Vec<Folder>, StoreError>;

    /// `page` counts from 1.
    async fn folder(&self, login: &Login, folder: &str, page: u32) -> Result<FolderPage, StoreError>;

    /// The folders and the raw message, now marked read.
    async fn open(&self, login: &Login, folder: &str, uid: u32) -> Result<Option<(Vec<Folder>, Vec<u8>)>, StoreError>;

    /// The raw message, left as it is.
    async fn raw(&self, login: &Login, folder: &str, uid: u32) -> Result<Option<Vec<u8>>, StoreError>;

    /// After sending: keeps `copy` in Sent, marks the message it answers, and removes its draft.
    async fn sent(
        &self,
        login: &Login,
        copy: &[u8],
        answers: Option<Place>,
        draft: Option<Place>,
    ) -> Result<(), StoreError>;

    /// Keeps `copy`, whose Message-ID is `id`, in Drafts, and removes the draft it `replaces`.
    async fn save_draft(
        &self,
        login: &Login,
        copy: &[u8],
        id: &str,
        replaces: Option<Place>,
    ) -> Result<Place, StoreError>;
}

#[derive(Debug)]
pub struct LiveStore {
    host: String,
    port: u16,
    allow_invalid_certs: bool,
}

#[singleton(as = dyn MailStore)]
async fn live_store() -> laravel::Result<LiveStore> {
    let config = laravel::config();
    Ok(LiveStore::new(
        config.section::<Webmail>(),
        config.section::<MailServer>(),
    ))
}

type Imap = Session<TlsStream<TcpStream>>;

impl LiveStore {
    #[must_use]
    pub fn new(webmail: &Webmail, server: &MailServer) -> Self {
        Self {
            host: webmail
                .imap_host
                .clone()
                .filter(|host| !host.is_empty())
                .unwrap_or_else(|| server.hostname.clone()),
            port: webmail.imap_port,
            allow_invalid_certs: webmail.imap_allow_invalid_certs,
        }
    }

    async fn connect(&self, login: &Login) -> Result<Imap, StoreError> {
        let unreachable = |error: std::io::Error| StoreError::Unreachable(error.to_string());
        let tls = build_tls_connector(self.allow_invalid_certs).map_err(StoreError::Unreachable)?;
        let name = self
            .host
            .clone()
            .try_into()
            .map_err(|_| StoreError::Unreachable(format!("{} is not a host name", self.host)))?;
        let tcp = TcpStream::connect((self.host.as_str(), self.port))
            .await
            .map_err(unreachable)?;
        let mut client = Client::new(tls.connect(name, tcp).await.map_err(unreachable)?);
        client
            .read_response()
            .await
            .map_err(unreachable)?
            .ok_or_else(|| StoreError::Unreachable("it closed the connection".to_owned()))?;
        client
            .login(login.address.as_str(), login.password.expose())
            .await
            .map_err(|(error, _)| refused(error))
    }
}

/// A sign-in the server turned down. Being busy isn't a wrong password.
fn refused(error: ImapError) -> StoreError {
    match error {
        ImapError::No(reply) => {
            let lower = reply.to_ascii_lowercase();
            if ["unavailable", "temporary", "limit", "maximum number"]
                .iter()
                .any(|busy| lower.contains(busy))
            {
                StoreError::Unreachable(reply)
            } else {
                StoreError::WrongPassword
            }
        }
        // A password with a line break can't be sent, so it can't be right.
        ImapError::Validate(_) => StoreError::WrongPassword,
        other => other.into(),
    }
}

async fn within<T>(work: impl Future<Output = Result<T, StoreError>>) -> Result<T, StoreError> {
    tokio::time::timeout(TIMEOUT, work)
        .await
        .unwrap_or_else(|_| Err(StoreError::Unreachable("it took too long to answer".to_owned())))
}

/// Each folder that can hold mail, and what the server says it is for.
async fn names(imap: &mut Imap) -> Result<Vec<(String, Option<Kind>)>, StoreError> {
    let names: Vec<_> = imap.list(Some(""), Some("*")).await?.try_collect().await?;
    Ok(names
        .iter()
        .filter(|name| !name.attributes().contains(&NameAttribute::NoSelect))
        .map(|name| {
            let kind = name.attributes().iter().find_map(|attribute| match attribute {
                NameAttribute::Drafts => Some(Kind::Drafts),
                NameAttribute::Sent => Some(Kind::Sent),
                NameAttribute::Archive => Some(Kind::Archive),
                NameAttribute::Junk => Some(Kind::Junk),
                NameAttribute::Trash => Some(Kind::Trash),
                _ => None,
            });
            (name.name().to_owned(), kind)
        })
        .collect())
}

async fn folders(imap: &mut Imap) -> Result<Vec<Folder>, StoreError> {
    let mut folders = Vec::new();
    for (name, kind) in names(imap).await? {
        let unread = imap.status(&name, "(UNSEEN)").await?.unseen.unwrap_or(0);
        folders.push(Folder::new(&name, kind, unread));
    }
    folders.sort_by_key(|folder| (folder.kind, folder.name.to_lowercase()));
    Ok(folders)
}

/// Puts a message in the folder of this kind, making the folder if there is none.
async fn file_in(
    imap: &mut Imap,
    names: &[(String, Option<Kind>)],
    kind: Kind,
    new_name: &str,
    flags: &str,
    copy: &[u8],
) -> Result<String, StoreError> {
    let found = names.iter().find(|(_, told)| *told == Some(kind)).or_else(|| {
        names
            .iter()
            .find(|(name, told)| Folder::new(name, *told, 0).kind == kind)
    });
    let folder = if let Some((name, _)) = found {
        name.clone()
    } else {
        imap.create(new_name).await?;
        new_name.to_owned()
    };
    imap.append(&folder, Some(flags), None, copy).await?;
    Ok(folder)
}

/// Removes a draft for good. Nothing outside a drafts folder is ever removed, whatever was asked.
async fn remove_draft(imap: &mut Imap, names: &[(String, Option<Kind>)], place: &Place) -> Result<(), StoreError> {
    let is_draft = names
        .iter()
        .any(|(name, kind)| *name == place.folder && Folder::new(name, *kind, 0).kind == Kind::Drafts);
    if !is_draft {
        return Ok(());
    }
    select(imap, &place.folder).await?;
    let uid = place.uid.to_string();
    let _: Vec<_> = imap
        .uid_store(&uid, "+FLAGS.SILENT (\\Deleted)")
        .await?
        .try_collect()
        .await?;
    let _: Vec<_> = imap.uid_expunge(&uid).await?.try_collect().await?;
    Ok(())
}

/// Opens the folder and says how many messages it has.
async fn select(imap: &mut Imap, folder: &str) -> Result<u32, StoreError> {
    match imap.select(folder).await {
        Ok(selected) => Ok(selected.exists),
        Err(ImapError::No(_) | ImapError::Validate(_)) => Err(StoreError::NoSuchFolder),
        Err(error) => Err(error.into()),
    }
}

async fn fetch_raw(imap: &mut Imap, uid: u32) -> Result<Option<Vec<u8>>, StoreError> {
    let found: Vec<_> = imap
        .uid_fetch(uid.to_string(), "(UID BODY.PEEK[])")
        .await?
        .try_collect()
        .await?;
    Ok(found
        .iter()
        .find(|message| message.uid == Some(uid))
        .and_then(|message| message.body())
        .map(<[u8]>::to_vec))
}

/// The sequence numbers on a page, newest first: `51:100` is page 1 of 100.
fn range(total: u32, page: u32) -> Option<(u32, u32)> {
    let last = total.checked_sub(page.saturating_sub(1).saturating_mul(PAGE))?;
    (last > 0).then(|| (last.saturating_sub(PAGE - 1).max(1), last))
}

#[async_trait]
impl MailStore for LiveStore {
    async fn sign_in(&self, login: &Login) -> Result<(), StoreError> {
        within(async {
            self.connect(login).await?.logout().await?;
            Ok(())
        })
        .await
    }

    async fn folders(&self, login: &Login) -> Result<Vec<Folder>, StoreError> {
        within(async {
            let mut imap = self.connect(login).await?;
            let folders = folders(&mut imap).await?;
            imap.logout().await?;
            Ok(folders)
        })
        .await
    }

    async fn folder(&self, login: &Login, folder: &str, page: u32) -> Result<FolderPage, StoreError> {
        within(async {
            let mut imap = self.connect(login).await?;
            let folders = folders(&mut imap).await?;
            let total = select(&mut imap, folder).await?;
            let mut messages = Vec::new();
            if let Some((first, last)) = range(total, page) {
                let query = format!("(UID FLAGS INTERNALDATE BODY.PEEK[HEADER.FIELDS ({SUMMARY_FIELDS})])");
                let mut found: Vec<_> = imap
                    .fetch(format!("{first}:{last}"), query)
                    .await?
                    .try_collect()
                    .await?;
                found.sort_by_key(|message| std::cmp::Reverse(message.message));
                messages = found
                    .iter()
                    .filter_map(|message| {
                        let flags: Vec<Flag<'_>> = message.flags().collect();
                        Some(Summary::parse(
                            message.uid?,
                            message.header()?,
                            message
                                .internal_date()
                                .and_then(|date| Timestamp::from_second(date.timestamp()).ok()),
                            !flags.contains(&Flag::Seen),
                            flags.contains(&Flag::Answered),
                        ))
                    })
                    .collect();
            }
            imap.logout().await?;
            Ok(FolderPage {
                folders,
                messages,
                total,
            })
        })
        .await
    }

    async fn open(&self, login: &Login, folder: &str, uid: u32) -> Result<Option<(Vec<Folder>, Vec<u8>)>, StoreError> {
        within(async {
            let mut imap = self.connect(login).await?;
            select(&mut imap, folder).await?;
            let raw = fetch_raw(&mut imap, uid).await?;
            if raw.is_some() {
                let _: Vec<_> = imap
                    .uid_store(uid.to_string(), "+FLAGS.SILENT (\\Seen)")
                    .await?
                    .try_collect()
                    .await?;
            }
            let folders = folders(&mut imap).await?;
            imap.logout().await?;
            Ok(raw.map(|raw| (folders, raw)))
        })
        .await
    }

    async fn raw(&self, login: &Login, folder: &str, uid: u32) -> Result<Option<Vec<u8>>, StoreError> {
        within(async {
            let mut imap = self.connect(login).await?;
            select(&mut imap, folder).await?;
            let raw = fetch_raw(&mut imap, uid).await?;
            imap.logout().await?;
            Ok(raw)
        })
        .await
    }

    async fn sent(
        &self,
        login: &Login,
        copy: &[u8],
        answers: Option<Place>,
        draft: Option<Place>,
    ) -> Result<(), StoreError> {
        within(async {
            let mut imap = self.connect(login).await?;
            let names = names(&mut imap).await?;
            file_in(&mut imap, &names, Kind::Sent, "Sent", "(\\Seen)", copy).await?;
            if let Some(place) = answers {
                select(&mut imap, &place.folder).await?;
                let _: Vec<_> = imap
                    .uid_store(place.uid.to_string(), "+FLAGS.SILENT (\\Answered)")
                    .await?
                    .try_collect()
                    .await?;
            }
            if let Some(place) = draft {
                remove_draft(&mut imap, &names, &place).await?;
            }
            imap.logout().await?;
            Ok(())
        })
        .await
    }

    async fn save_draft(
        &self,
        login: &Login,
        copy: &[u8],
        id: &str,
        replaces: Option<Place>,
    ) -> Result<Place, StoreError> {
        within(async {
            let mut imap = self.connect(login).await?;
            let names = names(&mut imap).await?;
            let folder = file_in(&mut imap, &names, Kind::Drafts, "Drafts", "(\\Draft \\Seen)", copy).await?;
            select(&mut imap, &folder).await?;
            let uid = imap
                .uid_search(format!("HEADER Message-ID \"{id}\""))
                .await?
                .into_iter()
                .max()
                .ok_or_else(|| StoreError::Unreachable("the saved draft can't be found".to_owned()))?;
            if let Some(place) = replaces {
                remove_draft(&mut imap, &names, &place).await?;
            }
            imap.logout().await?;
            Ok(Place { folder, uid })
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_run_from_the_newest_message_back() {
        assert_eq!(range(0, 1), None);
        assert_eq!(range(3, 1), Some((1, 3)));
        assert_eq!(range(120, 1), Some((71, 120)));
        assert_eq!(range(120, 3), Some((1, 20)));
        assert_eq!(range(120, 4), None);
        assert_eq!(range(100, 3), None);
    }

    #[test]
    fn a_busy_server_is_not_a_wrong_password() {
        let no = |reply: &str| refused(ImapError::No(reply.to_owned()));
        assert!(matches!(
            no("[AUTHENTICATIONFAILED] Authentication failed."),
            StoreError::WrongPassword
        ));
        assert!(matches!(
            no("[UNAVAILABLE] Temporary authentication failure."),
            StoreError::Unreachable(_)
        ));
    }
}

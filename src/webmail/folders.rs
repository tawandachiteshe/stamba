//! Folder names as IMAP sends them, and as people read them.

use base64ct::{Base64Unpadded, Encoding};
use serde::Serialize;

/// What a folder is for; the order is the sidebar's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Inbox,
    Drafts,
    Sent,
    Archive,
    Junk,
    Trash,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Folder {
    /// The name the mail server knows it by.
    pub id: String,
    /// The name to show.
    pub name: String,
    pub kind: Kind,
    pub unread: u32,
}

impl Folder {
    /// `kind` is what the server says the folder is for, if it does.
    #[must_use]
    pub fn new(id: &str, kind: Option<Kind>, unread: u32) -> Self {
        let kind = kind.unwrap_or_else(|| kind_by_name(id));
        Self {
            id: id.to_owned(),
            name: if kind == Kind::Inbox {
                "Inbox".to_owned()
            } else {
                decode(id)
            },
            kind,
            unread,
        }
    }
}

fn kind_by_name(id: &str) -> Kind {
    match id.to_ascii_lowercase().as_str() {
        "inbox" => Kind::Inbox,
        "drafts" => Kind::Drafts,
        "sent" | "sent items" | "sent messages" => Kind::Sent,
        "archive" => Kind::Archive,
        "junk" | "spam" => Kind::Junk,
        "trash" | "deleted items" | "deleted messages" => Kind::Trash,
        _ => Kind::Other,
    }
}

/// IMAP's modified UTF-7 (RFC 3501 §5.1.3): `&` starts base64 UTF-16 that `-` ends, and `&-` is
/// an ampersand. A name that isn't valid is shown as it came.
fn decode(id: &str) -> String {
    let mut name = String::new();
    let mut rest = id;
    while let Some((plain, after)) = rest.split_once('&') {
        name.push_str(plain);
        let Some((encoded, after)) = after.split_once('-') else {
            return id.to_owned();
        };
        if encoded.is_empty() {
            name.push('&');
        } else {
            let Ok(bytes) = Base64Unpadded::decode_vec(&encoded.replace(',', "/")) else {
                return id.to_owned();
            };
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_be_bytes(*pair))
                .collect();
            name.push_str(&String::from_utf16_lossy(&units));
        }
        rest = after;
    }
    name.push_str(rest);
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_with_accents_and_ampersands_read_normally() {
        for (id, name) in [
            ("Receipts", "Receipts"),
            ("R&-D", "R&D"),
            ("Entw&APw-rfe", "Entwürfe"),
            ("&U,BTFw-", "台北"),
            ("broken &name", "broken &name"),
        ] {
            assert_eq!(Folder::new(id, None, 0).name, name);
        }
    }

    #[test]
    fn usual_folders_are_recognised_without_the_servers_help() {
        assert_eq!(Folder::new("INBOX", None, 0).name, "Inbox");
        assert_eq!(Folder::new("Spam", None, 0).kind, Kind::Junk);
        assert_eq!(Folder::new("Old", Some(Kind::Archive), 0).kind, Kind::Archive);
    }
}

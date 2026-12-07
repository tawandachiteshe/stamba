//! Reading a mailbox the way Dovecot stores it in DMS: Maildir++, where the mailbox folder is
//! the Inbox and every other folder is a subfolder named `.Sent`, `.Archive.2024` and so on.
//! Only reads; Dovecot keeps working on the same files meanwhile.

use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;

/// Folders listed first, in this order, as mail apps show them.
const SPECIAL: [&str; 5] = ["Sent", "Drafts", "Archive", "Junk", "Trash"];
/// Left out unless picked: rarely wanted in an export (the design's defaults).
const OFF_BY_DEFAULT: [&str; 2] = ["Junk", "Trash"];

/// The Inbox's id. Other ids start with `.`, so this one can't clash.
pub const INBOX: &str = "INBOX";

/// One mail folder of a mailbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    /// [`INBOX`] for the Inbox, else the folder's directory name: `.Sent`, `.Archive.2024`.
    pub id: String,
    /// As people know it: `Inbox`, `Sent`, `Archive/2024`.
    pub name: String,
    dir: PathBuf,
}

impl Folder {
    /// A name safe as a file name inside an archive: `Archive/2024` becomes `Archive.2024`.
    #[must_use]
    pub fn file_name(&self) -> String {
        self.name.replace('/', ".")
    }

    /// The folder's messages, delivered at or after `since` (Unix seconds), oldest first.
    pub fn messages(&self, since: Option<i64>) -> io::Result<Vec<Message>> {
        let mut found = Vec::new();
        for sub in ["cur", "new"] {
            let entries = match std::fs::read_dir(self.dir.join(sub)) {
                Ok(entries) => entries,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            for entry in entries {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                // Dovecot may move a message between `new` and `cur` while we look.
                let Ok(metadata) = entry.metadata() else { continue };
                if !metadata.is_file() {
                    continue;
                }
                let delivered = delivered_at(&name).unwrap_or_else(|| modified(&metadata));
                if since.is_some_and(|since| delivered < since) {
                    continue;
                }
                found.push(Message {
                    path: entry.path(),
                    sub,
                    name,
                    size: metadata.len(),
                    delivered,
                });
            }
        }
        found.sort_by(|a, b| a.delivered.cmp(&b.delivered).then_with(|| a.name.cmp(&b.name)));
        Ok(found)
    }
}

/// One message file.
#[derive(Debug, Clone)]
pub struct Message {
    pub path: PathBuf,
    /// `cur` or `new`.
    pub sub: &'static str,
    /// The file name, which carries the flags after `:2,`.
    pub name: String,
    pub size: u64,
    /// Unix seconds.
    pub delivered: i64,
}

impl Message {
    /// The file name without flags, unique in the mailbox: a name for an `.eml` file.
    #[must_use]
    pub fn unique(&self) -> &str {
        self.name
            .split_once(':')
            .map_or(self.name.as_str(), |(unique, _)| unique)
    }
}

/// A folder's name from its id: `Inbox` for [`INBOX`], `Archive/2024` for `.Archive.2024`.
#[must_use]
pub fn name_of(id: &str) -> String {
    match id.strip_prefix('.') {
        Some(rest) if !rest.is_empty() => rest.replace('.', "/"),
        _ => "Inbox".to_owned(),
    }
}

/// Maildir names begin with the delivery time: `1796454189.M793452P64.mail,S=2041:2,S`.
fn delivered_at(name: &str) -> Option<i64> {
    name.split_once('.')?.0.parse().ok()
}

fn modified(metadata: &std::fs::Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|age| i64::try_from(age.as_secs()).ok())
        .unwrap_or(0)
}

/// The mailbox's folders, Inbox and the special ones first. A missing mailbox folder (no mail
/// delivered yet) has none.
pub fn folders(root: &Path) -> io::Result<Vec<Folder>> {
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let mut folders = vec![Folder {
        id: INBOX.to_owned(),
        name: name_of(INBOX),
        dir: root.to_owned(),
    }];
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let id = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = id.strip_prefix('.') else { continue };
        // Not a symlink, and a real folder: Dovecot puts `cur` in every one.
        if rest.is_empty() || !entry.file_type()?.is_dir() || !entry.path().join("cur").is_dir() {
            continue;
        }
        folders.push(Folder {
            name: name_of(&id),
            dir: entry.path(),
            id,
        });
    }
    let rank = |folder: &Folder| {
        if folder.id == INBOX {
            return 0;
        }
        SPECIAL
            .iter()
            .position(|special| *special == folder.name)
            .map_or(SPECIAL.len() + 1, |at| at + 1)
    };
    folders.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.name.cmp(&b.name)));
    Ok(folders)
}

/// What the export dialog shows for a folder.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub name: String,
    pub messages: u64,
    pub bytes: u64,
    pub picked: bool,
}

/// Counts and sizes of every folder, for the dialog.
pub fn summaries(root: &Path) -> io::Result<Vec<Summary>> {
    folders(root)?
        .into_iter()
        .map(|folder| {
            let messages = folder.messages(None)?;
            Ok(Summary {
                messages: messages.len() as u64,
                bytes: messages.iter().map(|message| message.size).sum(),
                picked: !OFF_BY_DEFAULT.contains(&folder.name.as_str()),
                id: folder.id,
                name: folder.name,
            })
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A small Maildir++ mailbox: Inbox with two messages, Sent with one, Junk with one.
    pub(crate) fn mailbox(root: &Path) {
        let write = |path: &str, body: &str| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, body).unwrap();
        };
        write(
            "cur/1796000000.M1P1.mail,S=60:2,S",
            "From: ana@zimfin.co.zw\nSubject: Budget\n\nFrom the top: figures.\n",
        );
        write(
            "new/1796100000.M2P1.mail,S=40",
            "From: ben@zimfin.co.zw\nSubject: Hi\n\nHello\n",
        );
        write(
            ".Sent/cur/1796050000.M3P1.mail:2,S",
            "To: ana@zimfin.co.zw\nSubject: Re: Budget\n\nYes\n",
        );
        write(".Junk/cur/1796060000.M4P1.mail:2,", "Subject: Win\n\nPrize\n");
        std::fs::create_dir_all(root.join(".Archive.2024/cur")).unwrap();
        std::fs::create_dir_all(root.join("home")).unwrap();
        write("dovecot-uidlist", "3 V1 N4\n");
    }

    #[test]
    fn lists_folders_as_mail_apps_name_them() {
        let dir = tempfile::tempdir().unwrap();
        mailbox(dir.path());
        let summaries = summaries(dir.path()).unwrap();
        let names: Vec<_> = summaries
            .iter()
            .map(|s| (s.name.as_str(), s.messages, s.picked))
            .collect();
        assert_eq!(
            names,
            [
                ("Inbox", 2, true),
                ("Sent", 1, true),
                ("Junk", 1, false),
                ("Archive/2024", 0, true)
            ]
        );
        assert_eq!(summaries[1].id, ".Sent");
        assert!(summaries[0].bytes > 0);
    }

    #[test]
    fn filters_by_delivery_time() {
        let dir = tempfile::tempdir().unwrap();
        mailbox(dir.path());
        let inbox = &folders(dir.path()).unwrap()[0];
        let all = inbox.messages(None).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].unique(), "1796000000.M1P1.mail,S=60", "oldest first, flags off");
        assert_eq!(inbox.messages(Some(1_796_050_000)).unwrap().len(), 1);
    }

    #[test]
    fn a_mailbox_without_mail_yet_has_no_folders() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(folders(&dir.path().join("nobody")).unwrap(), Vec::new());
    }
}

//! A mailbox's own calendars and address books, read from Radicale's storage for an export:
//! each calendar becomes one `.ics` and each address book one `.vcf`, as calendar and contacts
//! apps import them. Calendars shared with the mailbox by others are links in its folder and
//! are left out; they belong to someone else.

use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Calendar,
    AddressBook,
}

/// Radicale's `.Radicale.props`, of which only the type matters here.
#[derive(Debug, Deserialize)]
struct Props {
    tag: Option<String>,
}

/// One collection of the mailbox's own.
#[derive(Debug, Clone)]
pub struct Collection {
    pub kind: Kind,
    /// Its folder name, such as `personal`: also its file name in the archive.
    pub name: String,
    dir: PathBuf,
}

impl Collection {
    /// `calendars/personal.ics` or `contacts/contacts.vcf`.
    #[must_use]
    pub fn path_in_archive(&self) -> String {
        match self.kind {
            Kind::Calendar => format!("calendars/{}.ics", self.name),
            Kind::AddressBook => format!("contacts/{}.vcf", self.name),
        }
    }

    /// The whole collection as one file.
    pub fn export(&self) -> io::Result<String> {
        let extension = match self.kind {
            Kind::Calendar => "ics",
            Kind::AddressBook => "vcf",
        };
        let mut items = Vec::new();
        let mut entries: Vec<_> = std::fs::read_dir(&self.dir)?.collect::<io::Result<_>>()?;
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            if entry.file_type()?.is_file() && path.extension().is_some_and(|ext| ext == extension) {
                items.push(std::fs::read_to_string(path)?);
            }
        }
        Ok(match self.kind {
            Kind::Calendar => merge_calendars(&items),
            Kind::AddressBook => items.iter().fold(String::new(), |mut out, card| {
                out.push_str(card.trim_end());
                out.push_str("\r\n");
                out
            }),
        })
    }
}

/// The mailbox's collections under Radicale's `collection-root/<login>`, calendars first.
pub fn collections(user: &Path) -> io::Result<Vec<Collection>> {
    let entries = match std::fs::read_dir(user) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        // A share from someone else is a symlink, which `file_type` doesn't follow.
        if name.starts_with('.') || !entry.file_type()?.is_dir() {
            continue;
        }
        let Ok(props) = std::fs::read_to_string(entry.path().join(".Radicale.props")) else {
            continue;
        };
        let kind = match serde_json::from_str::<Props>(&props)
            .ok()
            .and_then(|props| props.tag)
            .as_deref()
        {
            Some("VCALENDAR") => Kind::Calendar,
            Some("VADDRESSBOOK") => Kind::AddressBook,
            _ => continue,
        };
        found.push(Collection {
            kind,
            name,
            dir: entry.path(),
        });
    }
    found.sort_by(|a, b| {
        (a.kind == Kind::AddressBook)
            .cmp(&(b.kind == Kind::AddressBook))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(found)
}

/// Radicale keeps one event per file; an import wants one calendar. Each file's components go
/// into one `VCALENDAR`, with each time zone once.
fn merge_calendars(items: &[String]) -> String {
    let mut zones: Vec<(String, Vec<&str>)> = Vec::new();
    let mut components: Vec<Vec<&str>> = Vec::new();
    for item in items {
        let mut depth = 0usize;
        let mut current: Vec<&str> = Vec::new();
        for line in item.lines() {
            let line = line.trim_end_matches('\r');
            if line.starts_with("BEGIN:") {
                depth += 1;
            }
            if depth >= 2 {
                current.push(line);
            }
            if line.starts_with("END:") {
                depth = depth.saturating_sub(1);
                if depth == 1 && !current.is_empty() {
                    let component = std::mem::take(&mut current);
                    if component[0] == "BEGIN:VTIMEZONE" {
                        let tzid = component
                            .iter()
                            .find_map(|line| line.strip_prefix("TZID:"))
                            .unwrap_or_default()
                            .to_owned();
                        if !zones.iter().any(|(known, _)| *known == tzid) {
                            zones.push((tzid, component));
                        }
                    } else {
                        components.push(component);
                    }
                }
            }
        }
    }
    let mut out = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Stamba//Mail export//EN\r\n");
    for line in zones
        .iter()
        .flat_map(|(_, lines)| lines)
        .chain(components.iter().flatten())
    {
        out.push_str(line);
        out.push_str("\r\n");
    }
    out.push_str("END:VCALENDAR\r\n");
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const ZONE: &str = "BEGIN:VTIMEZONE\r\nTZID:Africa/Harare\r\nBEGIN:STANDARD\r\nDTSTART:19700101T000000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0200\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n";

    fn event(uid: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Apple//EN\r\n{ZONE}BEGIN:VEVENT\r\nUID:{uid}\r\nDTSTART;TZID=Africa/Harare:20261208T140000\r\nSUMMARY:A long summary that\r\n  goes on\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    }

    /// A user folder like Radicale's: Personal with two events, Contacts with one card, and a
    /// calendar someone shared with them (a symlink).
    pub(crate) fn user_folder(user: &Path) {
        let personal = user.join("personal");
        std::fs::create_dir_all(&personal).unwrap();
        std::fs::write(
            personal.join(".Radicale.props"),
            r#"{"tag": "VCALENDAR", "D:displayname": "Personal"}"#,
        )
        .unwrap();
        std::fs::write(personal.join("a.ics"), event("one@x")).unwrap();
        std::fs::write(personal.join("b.ics"), event("two@x")).unwrap();
        let contacts = user.join("contacts");
        std::fs::create_dir_all(&contacts).unwrap();
        std::fs::write(contacts.join(".Radicale.props"), r#"{"tag": "VADDRESSBOOK"}"#).unwrap();
        std::fs::write(
            contacts.join("c.vcf"),
            "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ana\r\nEND:VCARD\r\n",
        )
        .unwrap();
        std::os::unix::fs::symlink(&personal, user.join("shared-1-team")).unwrap();
    }

    #[test]
    fn exports_own_calendars_as_one_file_each() {
        let dir = tempfile::tempdir().unwrap();
        user_folder(dir.path());
        let found = collections(dir.path()).unwrap();
        let paths: Vec<_> = found.iter().map(Collection::path_in_archive).collect();
        assert_eq!(
            paths,
            ["calendars/personal.ics", "contacts/contacts.vcf"],
            "no shared link"
        );

        let calendar = found[0].export().unwrap();
        assert_eq!(calendar.matches("BEGIN:VCALENDAR").count(), 1);
        assert_eq!(calendar.matches("BEGIN:VEVENT").count(), 2);
        assert_eq!(calendar.matches("BEGIN:VTIMEZONE").count(), 1, "each zone once");
        assert!(calendar.contains("that\r\n  goes on"), "folded lines kept");
        assert!(calendar.ends_with("END:VEVENT\r\nEND:VCALENDAR\r\n"));

        assert_eq!(found[1].export().unwrap().matches("BEGIN:VCARD").count(), 1);
    }

    #[test]
    fn no_radicale_folder_means_nothing_to_add() {
        let dir = tempfile::tempdir().unwrap();
        assert!(collections(&dir.path().join("nobody")).unwrap().is_empty());
    }
}

//! Shared calendars in Radicale's own files (Phase 7 spike, 2026-12-05).
//!
//! A shared calendar is a folder under its owner in Radicale's storage. Each person it is shared
//! with gets a link to it in their own folder, `shared-<id>`, so their app finds it on the next
//! sync as if it were theirs. Radicale's rights file says who may open each link: read-only or
//! read-write. A link with no matching rule opens for nobody, so a stale link never leaks.
//!
//! Radicale reads the rights file only at start-up; `deploy/radicale/stamba_rights.py` reloads it
//! when it changes. No framework types live here. All I/O is blocking.

use std::fmt::{self, Write as _};
use std::fs::File;
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::calendars::Collection;
use crate::mailserver::Address;
use crate::mailserver::atomic;

/// Each person's link to a shared calendar starts with this, followed by its id.
const LINK_PREFIX: &str = "shared-";
/// Folder names Radicale gives every mailbox, or that our links use.
const RESERVED_PATHS: [&str; 2] = ["personal", "contacts"];
const MAX_PATH_CHARS: usize = 40;

/// Radicale's data folder: the rights file and the storage beneath `collections/`.
#[derive(Debug, Clone)]
pub struct RadicaleDir(PathBuf);

impl RadicaleDir {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self(root.into())
    }

    #[must_use]
    pub fn rights(&self) -> PathBuf {
        self.0.join("rights")
    }

    /// One mailbox's folder; Radicale makes it on first sign-in.
    #[must_use]
    pub fn user(&self, login: &Address) -> PathBuf {
        self.0.join("collections/collection-root").join(login.as_str())
    }

    #[must_use]
    pub fn calendar(&self, owner: &Address, path: &CalendarPath) -> PathBuf {
        self.user(owner).join(path.as_str())
    }

    /// A mailbox's own calendar, where invites go.
    #[must_use]
    pub fn personal(&self, login: &Address) -> PathBuf {
        self.user(login).join("personal")
    }

    fn root(&self) -> PathBuf {
        self.collections().join("collection-root")
    }

    /// Radicale's storage: the users' tree and its lock.
    #[must_use]
    pub fn collections(&self) -> PathBuf {
        self.0.join("collections")
    }

    /// Radicale's own storage lock: it holds it shared while reading and exclusive while
    /// writing (`flock` on `collections/.Radicale.lock`). Ours is exclusive and lasts until the
    /// returned file is dropped, so Radicale never reads a half-made change.
    pub fn lock(&self) -> io::Result<File> {
        let folder = self.collections();
        std::fs::create_dir_all(&folder)?;
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(folder.join(".Radicale.lock"))?;
        file.lock()?;
        Ok(file)
    }
}

/// A calendar's folder name under its owner: lower-case letters, digits and single dashes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CalendarPath(String);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` can't be a calendar folder")]
pub struct CalendarPathError(String);

impl CalendarPath {
    /// `Clinic bookings` → `clinic-bookings`; `None` when nothing usable is left, or the
    /// result is a name Radicale or the links already use.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let mut path = String::new();
        for c in name.trim().to_lowercase().chars() {
            if c.is_ascii_alphanumeric() {
                path.push(c);
            } else if !path.is_empty() && !path.ends_with('-') {
                path.push('-');
            }
        }
        path.truncate(MAX_PATH_CHARS);
        path.trim_end_matches('-').parse().ok()
    }

    /// The same path with `-2`, `-3`… on the end, for when the first choice is taken.
    #[must_use]
    pub fn numbered(&self, n: u32) -> Self {
        let suffix = format!("-{n}");
        let mut base = self.0.clone();
        base.truncate(MAX_PATH_CHARS - suffix.len());
        Self(format!("{}{suffix}", base.trim_end_matches('-')))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for CalendarPath {
    type Err = CalendarPathError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let ok = !value.is_empty()
            && value.len() <= MAX_PATH_CHARS
            && !value.starts_with('-')
            && !value.ends_with('-')
            && !value.contains("--")
            && value
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && !RESERVED_PATHS.contains(&value)
            && !value.starts_with(LINK_PREFIX);
        if ok {
            Ok(Self(value.to_owned()))
        } else {
            Err(CalendarPathError(value.to_owned()))
        }
    }
}

impl fmt::Display for CalendarPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    View,
    Edit,
}

impl Access {
    /// Radicale's lower-case letters apply to calendars and address books.
    fn letters(self) -> &'static str {
        match self {
            Self::View => "r",
            Self::Edit => "rw",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Member {
    pub login: Address,
    pub access: Access,
}

/// One shared calendar and everyone it is shared with, as the database has it.
#[derive(Debug, Clone)]
pub struct Shared {
    pub id: u64,
    pub owner: Address,
    pub path: CalendarPath,
    pub name: String,
    pub members: Vec<Member>,
}

#[derive(Debug, thiserror::Error)]
pub enum SharingError {
    #[error("{0} has characters Radicale's rights file can't hold")]
    Unsafe(Address),
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
}

trait Context<T> {
    fn at(self, path: &Path) -> Result<T, SharingError>;
}

impl<T> Context<T> for io::Result<T> {
    fn at(self, path: &Path) -> Result<T, SharingError> {
        self.map_err(|source| SharingError::Io {
            path: path.to_owned(),
            source,
        })
    }
}

/// Makes the files match `calendars`, the full list: creates missing calendars, adds and
/// removes links, and rewrites the rights file if it changed. Safe to repeat.
pub fn write(dir: &RadicaleDir, calendars: &[Shared]) -> Result<(), SharingError> {
    for login in calendars
        .iter()
        .flat_map(|calendar| std::iter::once(&calendar.owner).chain(calendar.members.iter().map(|m| &m.login)))
    {
        if !login.is_plain() {
            return Err(SharingError::Unsafe(login.clone()));
        }
    }

    let lock_path = dir.0.join("collections/.Radicale.lock");
    let _lock = dir.lock().at(&lock_path)?;
    let mut wanted = Vec::new();
    for calendar in calendars {
        ensure_calendar(dir, calendar)?;
        for member in &calendar.members {
            let link = dir.user(&member.login).join(link_name(calendar.id));
            ensure_link(&link, &format!("../{}/{}", calendar.owner.as_str(), calendar.path))?;
            wanted.push(link);
        }
    }
    remove_stale_links(dir, &wanted)?;

    let rights = rights_file(calendars);
    let path = dir.rights();
    if std::fs::read_to_string(&path).ok().as_deref() != Some(rights.as_str()) {
        atomic::write(&path, &rights).at(&path)?;
    }
    Ok(())
}

fn link_name(id: u64) -> String {
    format!("{LINK_PREFIX}{id}")
}

/// Creates the calendar as Radicale would on MKCALENDAR. An existing folder is left alone: it
/// may hold events, and its owner may have renamed it in their app.
fn ensure_calendar(dir: &RadicaleDir, calendar: &Shared) -> Result<(), SharingError> {
    let folder = dir.calendar(&calendar.owner, &calendar.path);
    if folder.is_dir() {
        return Ok(());
    }
    make_collection(&folder, &calendar.name, "VCALENDAR")
}

/// Gives `login` the Personal calendar and Contacts address book as Radicale makes them on
/// MKCALENDAR and MKCOL, for a mailbox whose password Stamba never had: one the mail server had
/// before Stamba managed it. Takes Radicale's lock. Returns what it made; an existing folder is
/// left as it is.
pub fn ensure_own(dir: &RadicaleDir, login: &Address) -> Result<Vec<Collection>, SharingError> {
    if !login.is_plain() {
        return Err(SharingError::Unsafe(login.clone()));
    }
    let lock_path = dir.collections().join(".Radicale.lock");
    let _lock = dir.lock().at(&lock_path)?;
    let mut made = Vec::new();
    for collection in Collection::ALL {
        let folder = dir.user(login).join(collection.path());
        if !folder.is_dir() {
            make_collection(&folder, collection.display_name(), collection.tag())?;
            made.push(collection);
        }
    }
    Ok(made)
}

fn make_collection(folder: &Path, name: &str, tag: &'static str) -> Result<(), SharingError> {
    std::fs::create_dir_all(folder).at(folder)?;
    let props = folder.join(".Radicale.props");
    atomic::write(&props, &props_json(name, tag)).at(&props)
}

#[derive(serde::Serialize)]
struct Props<'a> {
    #[serde(rename = "D:displayname")]
    display_name: &'a str,
    tag: &'static str,
}

fn props_json(name: &str, tag: &'static str) -> String {
    serde_json::to_string(&Props {
        display_name: name,
        tag,
    })
    .expect("two strings always serialize")
}

/// Points `link` at `target`, replacing a link that points elsewhere. Never touches a real
/// folder or file with that name.
fn ensure_link(link: &Path, target: &str) -> Result<(), SharingError> {
    match std::fs::read_link(link) {
        Ok(current) if current == Path::new(target) => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).at(link),
    }
    let parent = link.parent().expect("a link always sits in a user's folder");
    std::fs::create_dir_all(parent).at(parent)?;
    let temp = parent.join(format!(
        ".{}.stamba-tmp",
        link.file_name().unwrap_or_default().to_string_lossy()
    ));
    let _ = std::fs::remove_file(&temp);
    symlink(target, &temp).at(&temp)?;
    std::fs::rename(&temp, link).at(link)
}

/// Removes `shared-*` links nobody should have any more. Only links are removed.
fn remove_stale_links(dir: &RadicaleDir, wanted: &[PathBuf]) -> Result<(), SharingError> {
    let root = dir.root();
    let users = match std::fs::read_dir(&root) {
        Ok(users) => users,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).at(&root),
    };
    for user in users {
        let user = user.at(&root)?.path();
        let Ok(entries) = std::fs::read_dir(&user) else {
            continue;
        };
        for entry in entries {
            let entry = entry.at(&user)?;
            let is_ours = entry.file_name().to_string_lossy().starts_with(LINK_PREFIX);
            let is_link = entry.file_type().at(&entry.path())?.is_symlink();
            if is_ours && is_link && !wanted.contains(&entry.path()) {
                std::fs::remove_file(entry.path()).at(&entry.path())?;
            }
        }
    }
    Ok(())
}

/// Radicale's `owner_only` rules plus one rule per person and calendar. Rules are tried in
/// order and the first match wins, so share rules come before the rule that shuts every other
/// `shared-*` link, which comes before each user's full access to their own calendars.
#[must_use]
pub fn rights_file(calendars: &[Shared]) -> String {
    let mut rights = String::from(concat!(
        "# Written by Stamba from its shared calendars; edits here are replaced on the next change.\n",
        "[root]\nuser: .+\ncollection:\npermissions: R\n\n",
        "[principal]\nuser: .+\ncollection: {user}\npermissions: RW\n\n",
    ));
    for calendar in calendars {
        for member in &calendar.members {
            let login = regex_escaped(&member.login);
            let _ = write!(
                rights,
                "[share-{id}-{login_name}]\nuser: {login}\ncollection: {login}/{link}\npermissions: {access}\n\n",
                id = calendar.id,
                login_name = member.login.as_str(),
                link = link_name(calendar.id),
                access = member.access.letters(),
            );
        }
    }
    rights.push_str(concat!(
        "[unshared-links]\nuser: .+\ncollection: {user}/shared-[^/]+\npermissions:\n\n",
        "[calendars]\nuser: .+\ncollection: {user}/[^/]+\npermissions: rw\n",
    ));
    rights
}

/// Rules are Python regular expressions; a plain address only needs its dots and plus escaped.
fn regex_escaped(login: &Address) -> String {
    let mut escaped = String::with_capacity(login.as_str().len() + 4);
    for c in login.as_str().chars() {
        if matches!(c, '.' | '+') {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(value: &str) -> Address {
        value.parse().unwrap()
    }

    fn team(members: Vec<Member>) -> Shared {
        Shared {
            id: 7,
            owner: address("tawanda@chiteshe.co.zw"),
            path: "team".parse().unwrap(),
            name: "Team".into(),
            members,
        }
    }

    fn farai(access: Access) -> Member {
        Member {
            login: address("farai@nyamhunga-consulting.com"),
            access,
        }
    }

    #[test]
    fn folder_names_come_from_the_calendar_name() {
        let path = |name: &str| CalendarPath::from_name(name).map(|p| p.0);
        assert_eq!(path("Clinic bookings").as_deref(), Some("clinic-bookings"));
        assert_eq!(path("  Family (home) ").as_deref(), Some("family-home"));
        assert_eq!(path("Personal"), None, "Radicale already made that one");
        assert_eq!(path("Shared 4"), None, "would look like a link");
        assert_eq!(path("✨"), None);
        let long = CalendarPath::from_name(&"deliveries ".repeat(10)).unwrap();
        assert!(long.as_str().len() <= MAX_PATH_CHARS && !long.as_str().ends_with('-'));
        assert_eq!(long.numbered(12).as_str().len(), MAX_PATH_CHARS);
        assert_eq!(CalendarPath::from_name("Team").unwrap().numbered(2).as_str(), "team-2");
    }

    #[test]
    fn radicale_starts_with_the_rules_stamba_writes_when_nothing_is_shared() {
        let script = include_str!("../../deploy/radicale/start.sh");
        let rules = rights_file(&[]);
        let rules = rules.split_once('\n').expect("a comment line, then the rules").1;
        assert!(script.contains(rules), "deploy/radicale/start.sh is out of date");
    }

    #[test]
    fn share_rules_come_before_the_rules_that_would_shadow_them() {
        let rights = rights_file(&[team(vec![farai(Access::View)])]);
        let share = rights.find("user: farai@nyamhunga-consulting\\.com\ncollection: farai@nyamhunga-consulting\\.com/shared-7\npermissions: r\n").unwrap();
        let unshared = rights.find("[unshared-links]").unwrap();
        let own = rights.find("[calendars]").unwrap();
        assert!(share < unshared && unshared < own);
    }

    #[test]
    fn a_plus_in_a_login_is_not_a_regex_operator() {
        assert_eq!(regex_escaped(&address("a.b+c@x.com")), "a\\.b\\+c@x\\.com");
    }

    #[test]
    fn creates_the_calendar_links_it_and_writes_the_rule() {
        let root = tempfile::tempdir().unwrap();
        let dir = RadicaleDir::new(root.path());
        write(&dir, &[team(vec![farai(Access::Edit)])]).unwrap();

        let calendar = dir.calendar(&address("tawanda@chiteshe.co.zw"), &"team".parse().unwrap());
        assert_eq!(
            std::fs::read_to_string(calendar.join(".Radicale.props")).unwrap(),
            r#"{"D:displayname":"Team","tag":"VCALENDAR"}"#
        );
        let link = dir.user(&address("farai@nyamhunga-consulting.com")).join("shared-7");
        assert_eq!(
            std::fs::read_link(&link).unwrap(),
            Path::new("../tawanda@chiteshe.co.zw/team")
        );
        assert_eq!(
            std::fs::canonicalize(&link).unwrap(),
            std::fs::canonicalize(&calendar).unwrap()
        );
        assert!(
            std::fs::read_to_string(dir.rights())
                .unwrap()
                .contains("permissions: rw\n")
        );
    }

    #[test]
    fn unsharing_removes_only_our_links_and_keeps_the_events() {
        let root = tempfile::tempdir().unwrap();
        let dir = RadicaleDir::new(root.path());
        write(&dir, &[team(vec![farai(Access::View)])]).unwrap();
        let calendar = dir.calendar(&address("tawanda@chiteshe.co.zw"), &"team".parse().unwrap());
        std::fs::write(calendar.join("standup.ics"), "BEGIN:VCALENDAR").unwrap();
        let farai_dir = dir.user(&address("farai@nyamhunga-consulting.com"));
        std::fs::create_dir_all(farai_dir.join("shared-notes")).unwrap();

        write(&dir, &[team(vec![])]).unwrap();

        assert!(!farai_dir.join("shared-7").exists());
        assert!(
            farai_dir.join("shared-notes").is_dir(),
            "a real folder is never removed"
        );
        assert!(calendar.join("standup.ics").exists());
        assert!(!std::fs::read_to_string(dir.rights()).unwrap().contains("[share-"));
    }

    #[test]
    fn an_existing_calendar_folder_is_left_as_it_is() {
        let root = tempfile::tempdir().unwrap();
        let dir = RadicaleDir::new(root.path());
        let calendar = dir.calendar(&address("tawanda@chiteshe.co.zw"), &"team".parse().unwrap());
        std::fs::create_dir_all(&calendar).unwrap();
        std::fs::write(
            calendar.join(".Radicale.props"),
            r#"{"D:displayname": "Renamed in app"}"#,
        )
        .unwrap();

        write(&dir, &[team(vec![farai(Access::View)])]).unwrap();

        assert!(
            std::fs::read_to_string(calendar.join(".Radicale.props"))
                .unwrap()
                .contains("Renamed in app")
        );
    }
}

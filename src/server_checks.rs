//! What Settings › Server checks about the folders the dashboard shares with docker-mailserver
//! and Radicale (HANDOFF §2): each must be mounted, and writable or readable as the table says.

use std::io;
use std::path::Path;

/// What a folder check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probe {
    /// Readable, or writable when that was asked.
    Fine,
    /// The setting is empty.
    NotSet,
    Missing,
    /// It exists but can't be read, or can't be written when that was asked.
    Refused(String),
}

/// Whether the dashboard can create and remove a file in `dir`, as it must for DMS's config
/// folder and the exports folder. The probe file is a dotfile DMS doesn't watch, removed at once.
#[must_use]
pub fn writable(dir: Option<&Path>) -> Probe {
    let Some(dir) = dir else { return Probe::NotSet };
    if !dir.is_dir() {
        return Probe::Missing;
    }
    let probe = dir.join(format!(".stamba-write-check-{}", std::process::id()));
    let result = std::fs::write(&probe, b"").and_then(|()| std::fs::remove_file(&probe));
    result.map_or_else(|error| Probe::Refused(error.to_string()), |()| Probe::Fine)
}

/// Whether the dashboard can list `dir`, as it must for mail data and the mail logs.
#[must_use]
pub fn readable(dir: Option<&Path>) -> Probe {
    let Some(dir) = dir else { return Probe::NotSet };
    match std::fs::read_dir(dir) {
        Ok(_) => Probe::Fine,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Probe::Missing,
        Err(error) => Probe::Refused(error.to_string()),
    }
}

/// Whether the dashboard can open `file` in `dir`, as it must `mail.log`: a folder anyone may
/// list can still hold a log only root may read.
#[must_use]
pub fn readable_file(dir: Option<&Path>, file: &str) -> Probe {
    let Some(dir) = dir else { return Probe::NotSet };
    match readable(Some(dir)) {
        Probe::Fine => {}
        other => return other,
    }
    match std::fs::File::open(dir.join(file)) {
        Ok(_) => Probe::Fine,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Probe::Missing,
        Err(error) => Probe::Refused(format!("{file}: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_set_missing_readable_and_writable_apart() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(writable(None), Probe::NotSet);
        assert_eq!(readable(Some(&dir.path().join("nope"))), Probe::Missing);
        assert_eq!(readable(Some(dir.path())), Probe::Fine);
        assert_eq!(writable(Some(dir.path())), Probe::Fine);
        assert_eq!(
            std::fs::read_dir(dir.path()).unwrap().count(),
            0,
            "the probe file is gone"
        );
    }

    #[test]
    fn a_log_only_root_may_read_is_not_readable_though_its_folder_is() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(readable_file(Some(dir.path()), "mail.log"), Probe::Missing);
        let log = dir.path().join("mail.log");
        std::fs::write(&log, b"").unwrap();
        assert_eq!(readable_file(Some(dir.path()), "mail.log"), Probe::Fine);
        std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Root ignores permissions; the check only means something for anyone else.
        if std::fs::File::open(&log).is_err() {
            assert!(matches!(readable_file(Some(dir.path()), "mail.log"), Probe::Refused(_)));
        }
    }

    #[test]
    fn a_read_only_folder_is_not_writable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
        // Root ignores permissions; the check only means something for anyone else.
        if std::fs::write(dir.path().join("x"), b"").is_err() {
            assert!(matches!(writable(Some(dir.path())), Probe::Refused(_)));
        }
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

//! A deleted mailbox's calendars and address book. Radicale keeps a user's folder until someone
//! removes it, and a mailbox made later with the same address would sign in to it. So deleting
//! a mailbox moves the folder out of Radicale's tree into `collections/.stamba-deleted/`, where
//! nobody can sign in to it, and it is purged after [`KEEP_DAYS`]. Until then an admin can put
//! it back by hand.

use std::io;
use std::path::PathBuf;

use super::sharing::RadicaleDir;
use crate::mailserver::Address;

/// How long a deleted mailbox's calendars are kept, in case it was deleted by mistake.
pub const KEEP_DAYS: u64 = 30;
const SECONDS_PER_DAY: u64 = 24 * 60 * 60;

fn folder(dir: &RadicaleDir) -> PathBuf {
    dir.collections().join(".stamba-deleted")
}

/// Moves the mailbox's folder away, under Radicale's lock. `now` is Unix seconds, kept in the
/// new name so [`purge`] knows its age. Returns whether there was a folder.
pub fn retire(dir: &RadicaleDir, login: &Address, now: u64) -> io::Result<bool> {
    let from = dir.user(login);
    let _lock = dir.lock()?;
    if !from.is_dir() {
        return Ok(false);
    }
    let to = folder(dir);
    std::fs::create_dir_all(&to)?;
    std::fs::rename(&from, to.join(format!("{now}-{login}")))?;
    Ok(true)
}

/// Deletes what [`retire`] moved away more than [`KEEP_DAYS`] ago. Returns how many.
pub fn purge(dir: &RadicaleDir, now: u64) -> io::Result<usize> {
    let entries = match std::fs::read_dir(folder(dir)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    let cutoff = now.saturating_sub(KEEP_DAYS * SECONDS_PER_DAY);
    let mut purged = 0;
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let retired_at = name
            .to_string_lossy()
            .split_once('-')
            .and_then(|(at, _)| at.parse::<u64>().ok());
        if retired_at.is_some_and(|at| at < cutoff) {
            // A symlink (a share link can't be here, but never follow one) is removed, not walked.
            if entry.file_type()?.is_dir() {
                std::fs::remove_dir_all(entry.path())?;
            } else {
                std::fs::remove_file(entry.path())?;
            }
            purged += 1;
        }
    }
    Ok(purged)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = SECONDS_PER_DAY;

    #[test]
    fn retired_calendars_leave_radicale_and_are_purged_later() {
        let root = tempfile::tempdir().unwrap();
        let dir = RadicaleDir::new(root.path());
        let rudo: Address = "rudo@kopje-dental.co.zw".parse().unwrap();
        std::fs::create_dir_all(dir.personal(&rudo)).unwrap();
        std::fs::write(dir.personal(&rudo).join("dentist.ics"), "BEGIN:VCALENDAR").unwrap();

        let now = 1_796_000_000;
        assert!(retire(&dir, &rudo, now).unwrap());
        assert!(!dir.user(&rudo).exists(), "nobody can sign in to it");
        let kept = folder(&dir).join(format!("{now}-{rudo}"));
        assert!(kept.join("personal/dentist.ics").is_file(), "kept for a while");
        assert!(!retire(&dir, &rudo, now).unwrap(), "nothing left to move");

        assert_eq!(purge(&dir, now + (KEEP_DAYS - 1) * DAY).unwrap(), 0);
        assert!(kept.exists());
        assert_eq!(purge(&dir, now + (KEEP_DAYS + 1) * DAY).unwrap(), 1);
        assert!(!kept.exists());
    }

    #[test]
    fn purging_nothing_is_fine() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(purge(&RadicaleDir::new(root.path()), 1_796_000_000).unwrap(), 0);
    }
}

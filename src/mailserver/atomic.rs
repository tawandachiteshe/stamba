use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Replaces `path` so DMS only ever sees the old file or the whole new one: write a temp file
/// beside it, flush it to disk, rename it over the original, then flush the folder. The original's
/// mode is kept and the previous contents stay in a hidden `.bak` for one write.
pub fn write(path: &Path, contents: &str) -> io::Result<()> {
    let temp = sibling(path, "stamba-tmp")?;
    let result = write_temp(path, &temp, contents).and_then(|()| {
        if path.exists() {
            fs::copy(path, sibling(path, "stamba-bak")?)?;
        }
        fs::rename(&temp, path)
    });

    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result?;

    File::open(path.parent().unwrap_or(Path::new(".")))?.sync_all()
}

fn write_temp(path: &Path, temp: &Path, contents: &str) -> io::Result<()> {
    let mut file = File::create(temp)?;
    file.write_all(contents.as_bytes())?;
    if let Ok(original) = fs::metadata(path) {
        file.set_permissions(original.permissions())?;
    }
    file.sync_all()
}

fn sibling(path: &Path, suffix: &str) -> io::Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;

    Ok(path.with_file_name(format!(".{}.{suffix}", name.to_string_lossy())))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn replaces_the_file_and_keeps_its_mode_and_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("postfix-accounts.cf");
        fs::write(&path, "old\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();

        write(&path, "new\n").unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "new\n");
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(
            fs::read_to_string(dir.path().join(".postfix-accounts.cf.stamba-bak")).unwrap(),
            "old\n"
        );
        assert!(!dir.path().join(".postfix-accounts.cf.stamba-tmp").exists());
    }

    #[test]
    fn a_failed_write_leaves_the_original_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("postfix-accounts.cf");
        fs::write(&path, "old\n").unwrap();
        // A folder where the temp file should go makes the write fail before the rename.
        fs::create_dir(dir.path().join(".postfix-accounts.cf.stamba-tmp")).unwrap();

        assert!(write(&path, "new\n").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "old\n");
    }

    #[test]
    fn creates_a_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dovecot-quotas.cf");

        write(&path, "a@b.co:1G\n").unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "a@b.co:1G\n");
    }
}

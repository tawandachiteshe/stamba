use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// On the very first read, only this much of the end of the log is read, so a large log on a
/// long-running server doesn't stall the first run.
pub const FIRST_READ_BYTES: u64 = 20 * 1024 * 1024;
/// Most bytes read in one go; the next run carries on from there.
pub const MAX_READ_BYTES: u64 = 50 * 1024 * 1024;

/// Where the last read stopped: the file (by inode, which survives renames) and the byte after
/// the last complete line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub inode: u64,
    pub offset: u64,
}

/// Complete lines written since `cursor`, and where to continue next time. When logrotate has
/// moved the file to `<name>.1`, the rest of that file is read first.
pub fn read_new(path: &Path, cursor: Option<Cursor>) -> io::Result<(String, Option<Cursor>)> {
    let Some(current) = metadata(path)? else {
        return Ok((String::new(), cursor));
    };
    let mut text = String::new();
    let start = match cursor {
        None => current.len().saturating_sub(FIRST_READ_BYTES),
        Some(cursor) if cursor.inode == current.ino() && cursor.offset <= current.len() => cursor.offset,
        Some(cursor) => {
            // Rotated: finish the old file if it is still there as `<name>.1`.
            let rotated = rotated_path(path);
            if let Some(old) = metadata(&rotated)?.filter(|old| old.ino() == cursor.inode) {
                let (rest, _) = read_from(&rotated, cursor.offset.min(old.len()), MAX_READ_BYTES)?;
                text.push_str(&rest);
            }
            0
        }
    };
    let skip_partial = cursor.is_none() && start > 0;
    let (mut fresh, end) = read_from(path, start, MAX_READ_BYTES)?;
    if skip_partial {
        // Started mid-file: drop the first, cut-off line.
        if let Some(newline) = fresh.find('\n') {
            fresh.drain(..=newline);
        }
    }
    text.push_str(&fresh);

    Ok((
        text,
        Some(Cursor {
            inode: current.ino(),
            offset: end,
        }),
    ))
}

fn metadata(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn rotated_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".1");
    PathBuf::from(name)
}

/// Whole lines from `offset`, at most `limit` bytes, and the offset after the last full line.
fn read_from(path: &Path, offset: u64, limit: u64) -> io::Result<(String, u64)> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes)?;
    let complete = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |end| end + 1);
    bytes.truncate(complete);

    Ok((String::from_utf8_lossy(&bytes).into_owned(), offset + complete as u64))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn append(path: &Path, text: &str) {
        let mut file = fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }

    #[test]
    fn reads_only_whole_new_lines() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("mail.log");
        append(&log, "one\ntwo\nhal");

        let (text, cursor) = read_new(&log, None).unwrap();
        assert_eq!(text, "one\ntwo\n");

        append(&log, "f\nthree\n");
        let (text, cursor) = read_new(&log, cursor).unwrap();
        assert_eq!(text, "half\nthree\n");

        let (text, _) = read_new(&log, cursor).unwrap();
        assert_eq!(text, "");
    }

    #[test]
    fn finishes_the_rotated_file_then_reads_the_new_one() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("mail.log");
        append(&log, "old one\n");
        let (_, cursor) = read_new(&log, None).unwrap();
        append(&log, "old two\n");

        fs::rename(&log, dir.path().join("mail.log.1")).unwrap();
        append(&log, "new one\n");

        let (text, cursor) = read_new(&log, cursor).unwrap();
        assert_eq!(text, "old two\nnew one\n");
        let (text, _) = read_new(&log, cursor).unwrap();
        assert_eq!(text, "");
    }

    #[test]
    fn a_truncated_file_starts_again_from_the_top() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("mail.log");
        append(&log, "a long first line\n");
        let (_, cursor) = read_new(&log, None).unwrap();

        fs::OpenOptions::new().write(true).truncate(true).open(&log).unwrap();
        append(&log, "short\n");

        let (text, _) = read_new(&log, cursor).unwrap();
        assert_eq!(text, "short\n");
    }

    #[test]
    fn a_missing_log_reads_nothing() {
        let dir = tempfile::tempdir().unwrap();

        let (text, cursor) = read_new(&dir.path().join("mail.log"), None).unwrap();
        assert_eq!((text.as_str(), cursor), ("", None));
    }
}

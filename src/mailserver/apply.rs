//! Knowing when DMS has applied a change (S8). DMS polls its files every 2 s, then reloads Postfix
//! and Dovecot; both write a line to `mail.log`, which we can read. We note where the log ends
//! before writing, then wait for both lines to appear after that point.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const POSTFIX_RELOADED: &str = "]: reload -- version";
const DOVECOT_RELOADED: &str = "dovecot: master: Warning: SIGHUP received";
/// How often to look at the log; DMS itself polls every 2 s.
const POLL_INTERVAL: Duration = Duration::from_millis(250);
/// DMS normally applies within 2-7 s (S8); past this something is wrong.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, thiserror::Error)]
pub enum ApplyError {
    #[error("the mail server did not reload within {0:?}")]
    TimedOut(Duration),
    #[error("could not read the mail log: {0}")]
    Log(#[from] io::Error),
}

/// Lines appended to the mail log since a point in time.
pub trait LogSource {
    /// Complete lines written since the last call (or since the source was created).
    fn read_new_lines(&mut self) -> io::Result<String>;
}

pub trait Clock {
    fn now(&self) -> Instant;
    fn sleep(&self, duration: Duration);
}

#[derive(Debug, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

/// `mail.log`, read from where it ended when this was created.
#[derive(Debug)]
pub struct MailLog {
    path: PathBuf,
    offset: u64,
}

impl MailLog {
    /// Call before writing the file, so the reload lines that follow are not missed.
    pub fn from_end(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        let offset = match std::fs::metadata(&path) {
            Ok(metadata) => metadata.len(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
            Err(error) => return Err(error),
        };

        Ok(Self { path, offset })
    }
}

impl LogSource for MailLog {
    fn read_new_lines(&mut self) -> io::Result<String> {
        let mut file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
            Err(error) => return Err(error),
        };
        // logrotate replaced the file: the new one starts from the beginning.
        if file.metadata()?.len() < self.offset {
            self.offset = 0;
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;

        let complete = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |end| end + 1);
        self.offset += complete as u64;

        Ok(String::from_utf8_lossy(&bytes[..complete]).into_owned())
    }
}

/// Blocks until Postfix and Dovecot have both reloaded, or `timeout` passes.
pub fn wait_for_apply(log: &mut impl LogSource, clock: &impl Clock, timeout: Duration) -> Result<(), ApplyError> {
    let started = clock.now();
    let (mut postfix, mut dovecot) = (false, false);

    loop {
        let lines = log.read_new_lines()?;
        postfix |= lines.contains(POSTFIX_RELOADED);
        dovecot |= lines.contains(DOVECOT_RELOADED);
        if postfix && dovecot {
            return Ok(());
        }
        if clock.now().duration_since(started) >= timeout {
            return Err(ApplyError::TimedOut(timeout));
        }
        clock.sleep(POLL_INTERVAL);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::VecDeque;
    use std::fs::OpenOptions;
    use std::io::Write;

    use super::*;

    /// Lines copied from the lab's `mail.log` (DMS 17.0.0).
    const POSTFIX_LINE: &str = "2026-12-04T10:18:18.461356+00:00 mail postfix/master[1054]: reload -- version 3.10.13, configuration /etc/postfix\n";
    const DOVECOT_LINE: &str =
        "2026-12-04T10:18:18.490436+00:00 mail dovecot: master: Warning: SIGHUP received - reloading configuration\n";

    struct FakeClock {
        start: Instant,
        elapsed: Cell<Duration>,
    }

    impl FakeClock {
        fn new() -> Self {
            Self {
                start: Instant::now(),
                elapsed: Cell::new(Duration::ZERO),
            }
        }
    }

    impl Clock for FakeClock {
        fn now(&self) -> Instant {
            self.start + self.elapsed.get()
        }

        fn sleep(&self, duration: Duration) {
            self.elapsed.set(self.elapsed.get() + duration);
        }
    }

    struct Script(VecDeque<&'static str>);

    impl LogSource for Script {
        fn read_new_lines(&mut self) -> io::Result<String> {
            Ok(self.0.pop_front().unwrap_or_default().to_owned())
        }
    }

    #[test]
    fn done_once_both_services_have_reloaded() {
        let mut log = Script(VecDeque::from(["", POSTFIX_LINE, "", DOVECOT_LINE]));
        let clock = FakeClock::new();

        wait_for_apply(&mut log, &clock, DEFAULT_TIMEOUT).unwrap();

        assert_eq!(clock.elapsed.get(), POLL_INTERVAL * 3);
    }

    #[test]
    fn one_reload_alone_is_not_enough() {
        let mut log = Script(VecDeque::from([POSTFIX_LINE]));
        let clock = FakeClock::new();

        let error = wait_for_apply(&mut log, &clock, Duration::from_secs(5)).unwrap_err();

        assert!(matches!(error, ApplyError::TimedOut(_)));
        assert_eq!(clock.elapsed.get(), Duration::from_secs(5));
    }

    #[test]
    fn reloads_before_our_write_do_not_count() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.log");
        std::fs::write(&path, format!("{POSTFIX_LINE}{DOVECOT_LINE}")).unwrap();

        let mut log = MailLog::from_end(&path).unwrap();
        assert_eq!(log.read_new_lines().unwrap(), "");

        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(POSTFIX_LINE.as_bytes()).unwrap();
        file.write_all(&DOVECOT_LINE.as_bytes()[..20]).unwrap();
        assert_eq!(
            log.read_new_lines().unwrap(),
            POSTFIX_LINE,
            "half a line waits for the rest"
        );

        file.write_all(&DOVECOT_LINE.as_bytes()[20..]).unwrap();
        assert_eq!(log.read_new_lines().unwrap(), DOVECOT_LINE);
    }

    #[test]
    fn a_rotated_log_is_read_from_the_start() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mail.log");
        std::fs::write(&path, format!("{POSTFIX_LINE}{DOVECOT_LINE}")).unwrap();
        let mut log = MailLog::from_end(&path).unwrap();

        std::fs::write(&path, DOVECOT_LINE).unwrap();

        assert_eq!(log.read_new_lines().unwrap(), DOVECOT_LINE);
    }
}

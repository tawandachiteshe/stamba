use std::net::IpAddr;

use laravel::time::Timestamp;

/// How the mailbox signed in, from the Dovecot process that logged it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Imap,
    Pop3,
}

impl Protocol {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Imap => "IMAP",
            Self::Pop3 => "POP3",
        }
    }
}

/// A successful sign-in: `... dovecot: imap-login: Logged in: user=<a@b>, method=PLAIN, rip=1.2.3.4, ...`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Login {
    pub at: Timestamp,
    pub address: String,
    pub protocol: Protocol,
    pub ip: Option<IpAddr>,
}

/// `None` for every line that isn't a successful IMAP or POP3 sign-in, or whose time isn't the
/// RFC 3339 form DMS 17 writes.
#[must_use]
pub fn login(line: &str) -> Option<Login> {
    let (stamp, rest) = line.split_once(' ')?;
    let (_, rest) = rest.split_once(" dovecot: ")?;
    let (process, rest) = rest.split_once(": Logged in: ")?;
    let protocol = match process {
        "imap-login" => Protocol::Imap,
        "pop3-login" => Protocol::Pop3,
        _ => return None,
    };
    let address = field(rest, "user=")?.trim_start_matches('<').trim_end_matches('>');
    if address.is_empty() {
        return None;
    }

    Some(Login {
        at: stamp.parse().ok()?,
        address: address.to_lowercase(),
        protocol,
        ip: field(rest, "rip=").and_then(|ip| ip.parse().ok()),
    })
}

/// A refused sign-in: `imap-login: Login aborted: ... (auth failed, 1 attempts in 2 secs) ...: user=<a@b>, ..., rip=...`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedLogin {
    pub at: Timestamp,
    /// What was typed as the username; empty when the client gave none.
    pub address: String,
    pub protocol: Protocol,
    pub ip: Option<IpAddr>,
    pub attempts: u32,
}

#[must_use]
pub fn failed_login(line: &str) -> Option<FailedLogin> {
    let (stamp, rest) = line.split_once(' ')?;
    let (_, rest) = rest.split_once(" dovecot: ")?;
    let (process, rest) = rest.split_once(": ")?;
    let protocol = match process {
        "imap-login" => Protocol::Imap,
        "pop3-login" => Protocol::Pop3,
        _ => return None,
    };
    let (_, after) = rest.split_once("(auth failed, ")?;
    let attempts = after.split(' ').next()?.parse().ok()?;
    let (_, fields) = after.split_once("): ")?;
    let address = field(fields, "user=")
        .unwrap_or_default()
        .trim_start_matches('<')
        .trim_end_matches('>');

    Some(FailedLogin {
        at: stamp.parse().ok()?,
        address: address.to_lowercase(),
        protocol,
        ip: field(fields, "rip=").and_then(|ip| ip.parse().ok()),
        attempts,
    })
}

fn field<'a>(fields: &'a str, name: &str) -> Option<&'a str> {
    fields.split(", ").find_map(|part| part.strip_prefix(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Copied from the lab's `mail.log` (DMS 17.0.0).
    const IMAP: &str = "2026-12-04T12:01:16.332274+00:00 mail dovecot: imap-login: Logged in: user=<tawanda@hobbyclub.space>, method=PLAIN, rip=172.19.0.1, lip=172.19.0.2, mpid=21981, session=<atodos1hArasEwAB>";
    const FAILED: &str = "2026-12-04T12:00:13.456530+00:00 mail dovecot: imap-login: Login aborted: Connection closed (auth failed, 1 attempts in 2 secs) (auth_failed): user=<tawanda@hobbyclub.space>, method=PLAIN, rip=172.19.0.1, lip=172.19.0.2, session=<bgVAns1hbMCsEwAB>";
    const LOGOUT: &str = "2026-12-04T12:01:16.337010+00:00 mail dovecot: imap(tawanda@hobbyclub.space)<21981><atodos1hArasEwAB>: Disconnected: Logged out in=32 out=610";

    #[test]
    fn reads_a_successful_imap_sign_in() {
        let login = login(IMAP).unwrap();

        assert_eq!(login.address, "tawanda@hobbyclub.space");
        assert_eq!(login.protocol, Protocol::Imap);
        assert_eq!(login.ip, Some("172.19.0.1".parse().unwrap()));
        assert_eq!(login.at.to_string(), "2026-12-04T12:01:16.332274Z");
    }

    #[test]
    fn reads_pop3_and_tls_sign_ins() {
        let line = "2026-12-04T12:01:16+02:00 mail dovecot: pop3-login: Logged in: user=<Rudo@Kopje-Dental.co.zw>, method=PLAIN, rip=2001:db8::1, lip=10.0.0.2, mpid=1, TLS, session=<x>";
        let login = login(line).unwrap();

        assert_eq!(
            (login.protocol, login.address.as_str()),
            (Protocol::Pop3, "rudo@kopje-dental.co.zw")
        );
        assert_eq!(login.ip, Some("2001:db8::1".parse().unwrap()));
    }

    #[test]
    fn reads_a_refused_sign_in() {
        let failed = failed_login(FAILED).unwrap();

        assert_eq!(
            (failed.address.as_str(), failed.attempts),
            ("tawanda@hobbyclub.space", 1)
        );
        assert_eq!(failed.ip, Some("172.19.0.1".parse().unwrap()));
        assert_eq!(failed_login(IMAP), None);
    }

    #[test]
    fn ignores_failures_logouts_and_other_lines() {
        for line in [
            FAILED,
            LOGOUT,
            "",
            "garbage",
            "Dec  4 12:01:16 mail dovecot: imap-login: Logged in: user=<a@b.c>",
        ] {
            assert_eq!(login(line), None, "{line}");
        }
    }
}

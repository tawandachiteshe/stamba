//! Meeting invites that reach a mailbox go into its Personal calendar (HANDOFF §4).
//!
//! DMS's global Sieve script (`deploy/dms/before.dovecot.sieve`) pipes a copy of every message
//! with a calendar part to `deploy/dms/sieve-pipe/stamba-invite`, once per mailbox after aliases
//! are expanded. That script drops it, with the mailbox as an extra first line, into
//! `stamba-invites/` in DMS's config folder. The dashboard reads the folder every minute: an
//! invite waits there if the dashboard is down, and DMS never needs to reach the dashboard.
//!
//! Whether an invite may be added is decided from our own mail log (Rspamd's verdict and
//! DKIM result for the queue ID), never from headers in the message, which a sender can forge.
//! No framework types live here. All I/O is blocking.

use std::io;
use std::path::{Path, PathBuf};

use mail_parser::MessageParser;
use sha2::{Digest, Sha256};

use super::ical::{self, Invite, Method};
use super::sharing::RadicaleDir;
use crate::mailserver::{Address, atomic};

/// The first line the pipe script writes; ours, so a sender can't supply it.
const RECIPIENT_HEADER: &str = "X-Stamba-Recipient:";

/// One message the pipe script dropped.
#[derive(Debug, Clone)]
pub struct Dropped {
    pub recipient: Address,
    /// Our Postfix queue ID, from the topmost Postfix `Received` line.
    pub queue_id: Option<String>,
    pub from: Option<String>,
    pub subject: Option<String>,
    /// The `text/calendar` (or `application/ics`) part.
    pub calendar: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DropError {
    #[error("the file doesn't start with the recipient")]
    NoRecipient,
    #[error("the file is not an email")]
    NotAMessage,
}

impl Dropped {
    pub fn read(bytes: &[u8]) -> Result<Self, DropError> {
        let end = bytes.iter().position(|&b| b == b'\n').ok_or(DropError::NoRecipient)?;
        let first = std::str::from_utf8(&bytes[..end]).map_err(|_| DropError::NoRecipient)?;
        let recipient = first
            .trim_end_matches('\r')
            .strip_prefix(RECIPIENT_HEADER)
            .and_then(|value| value.trim().parse::<Address>().ok())
            .ok_or(DropError::NoRecipient)?;
        let raw = &bytes[end + 1..];
        let message = MessageParser::default().parse(raw).ok_or(DropError::NotAMessage)?;

        let calendar = message.parts().find_map(|part| {
            let calendar = part.is_content_type("text", "calendar") || part.is_content_type("application", "ics");
            if !calendar {
                return None;
            }
            part.text()
                .map(std::borrow::Cow::into_owned)
                .or_else(|| String::from_utf8(part.decoded().into_owned()).ok())
        });
        Ok(Self {
            recipient,
            queue_id: postfix_queue_id(raw),
            from: message
                .from()
                .and_then(|from| from.first())
                .and_then(|mailbox| mailbox.address().map(str::to_lowercase)),
            subject: message.subject().map(str::to_owned),
            calendar,
        })
    }
}

/// `Received: from … by mail.x (Postfix) with ESMTP id 4C39C2C91134 for <…>`: the first such
/// line from the top is the one our server added.
fn postfix_queue_id(raw: &[u8]) -> Option<String> {
    let head_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .or_else(|| raw.windows(2).position(|w| w == b"\n\n"))
        .unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..head_end]);
    let mut headers: Vec<String> = Vec::new();
    for line in head.lines() {
        let line = line.trim_end_matches('\r');
        match (line.starts_with([' ', '\t']), headers.last_mut()) {
            (true, Some(last)) => {
                last.push(' ');
                last.push_str(line.trim());
            }
            _ => headers.push(line.to_owned()),
        }
    }
    headers.iter().find_map(|header| {
        let (name, value) = header.split_once(':')?;
        if !name.eq_ignore_ascii_case("received") || !value.contains("(Postfix) with ") {
            return None;
        }
        let id = value.split_once(" id ")?.1;
        let id: String = id.chars().take_while(char::is_ascii_alphanumeric).collect();
        (!id.is_empty()).then_some(id)
    })
}

/// What our mail log says about the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verdict {
    pub spam: bool,
    /// A DKIM signature verified, or the sender signed in to this server (a colleague's
    /// invite: Rspamd only signs those, it doesn't verify them).
    pub authenticated: bool,
}

/// What happened to one invite for one mailbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Added,
    Updated,
    Cancelled,
    /// Checked and refused: worth showing why.
    NotAdded(String),
    /// Nothing to do: a reply, a repeat, or a cancellation of something not in the calendar.
    Ignored(String),
}

/// The checks that need no calendar. `own` is every address that delivers to the mailbox:
/// itself and the aliases (catch-alls as `@domain`) that point at it.
pub fn screen(invite: &Invite, verdict: Verdict, own: &[String]) -> Result<(), Outcome> {
    if let Method::Other(method) = &invite.method {
        return Err(Outcome::Ignored(match method.as_str() {
            "REPLY" => "An answer to an invitation, not an invitation".to_owned(),
            other => format!("Not an invitation ({other})"),
        }));
    }
    if verdict.spam {
        return Err(Outcome::NotAdded("Marked as spam".to_owned()));
    }
    if !verdict.authenticated {
        return Err(Outcome::NotAdded("Didn't pass DKIM".to_owned()));
    }
    let listed = invite.attendees.iter().any(|attendee| {
        own.iter().any(|address| match address.strip_prefix('@') {
            Some(domain) => attendee.rsplit_once('@').is_some_and(|(_, d)| d == domain),
            None => attendee == address,
        })
    });
    if !listed {
        return Err(Outcome::NotAdded("Not listed as an attendee".to_owned()));
    }
    if invite
        .organizer
        .as_ref()
        .is_some_and(|organizer| own.contains(organizer))
    {
        return Err(Outcome::Ignored("Their own invitation".to_owned()));
    }
    if invite.only_occurrences {
        return Err(Outcome::NotAdded(
            "Changes one occurrence of a series; open the email to update it".to_owned(),
        ));
    }
    Ok(())
}

/// Adds, updates or removes the event in the mailbox's Personal calendar, under Radicale's lock.
/// `from` is the message's sender; changing an event already in the calendar needs it to be on
/// the organiser's domain.
pub fn apply(dir: &RadicaleDir, mailbox: &Address, invite: &Invite, from: Option<&str>) -> io::Result<Outcome> {
    let calendar = dir.personal(mailbox);
    if !calendar.is_dir() {
        return Ok(Outcome::NotAdded(
            "This mailbox has no Personal calendar yet".to_owned(),
        ));
    }
    let _lock = dir.lock()?;
    let existing = find(&calendar, &invite.uid)?;

    if let Some((_, stored)) = &existing {
        if ical::organizer_of(stored) != invite.organizer {
            return Ok(Outcome::NotAdded(
                "The calendar has an event with this ID from another organiser".to_owned(),
            ));
        }
        if !same_domain(from, invite.organizer.as_deref()) {
            return Ok(Outcome::NotAdded(
                "Sent by someone outside the organiser's domain".to_owned(),
            ));
        }
    }

    match (&invite.method, existing) {
        (Method::Request, None) => {
            atomic::write_plain(&calendar.join(file_name(&invite.uid)), &invite.stored())?;
            Ok(Outcome::Added)
        }
        (Method::Request, Some((path, stored))) => {
            let current = ical::sequence_of(&stored).unwrap_or(0);
            if invite.sequence < current {
                return Ok(Outcome::Ignored("Older than the event in the calendar".to_owned()));
            }
            // A repeat keeps whatever the person already answered.
            if invite.sequence == current {
                return Ok(Outcome::Ignored("Already in the calendar".to_owned()));
            }
            atomic::write_plain(&path, &invite.stored())?;
            Ok(Outcome::Updated)
        }
        (Method::Cancel, None) => Ok(Outcome::Ignored("Not in the calendar".to_owned())),
        (Method::Cancel, Some((path, _))) => {
            std::fs::remove_file(path)?;
            Ok(Outcome::Cancelled)
        }
        (Method::Other(method), _) => Ok(Outcome::Ignored(format!("Not an invitation ({method})"))),
    }
}

fn same_domain(from: Option<&str>, organizer: Option<&str>) -> bool {
    let domain = |address: &str| address.rsplit_once('@').map(|(_, d)| d.to_ascii_lowercase());
    match (from.and_then(domain), organizer.and_then(domain)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// The event with this UID, whoever put it there (an app that accepted the invite first may
/// have stored it under its own name).
fn find(calendar: &Path, uid: &str) -> io::Result<Option<(PathBuf, String)>> {
    for entry in std::fs::read_dir(calendar)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || !name.ends_with(".ics") || !entry.file_type()?.is_file() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        if ical::has_uid(&text, uid) {
            return Ok(Some((entry.path(), text)));
        }
    }
    Ok(None)
}

/// UIDs can hold any character; file names in Radicale's storage can't.
fn file_name(uid: &str) -> String {
    let digest = hex::encode(Sha256::digest(uid.as_bytes()));
    format!("invite-{}.ics", &digest[..32])
}

#[cfg(test)]
mod tests {
    use super::*;

    const FARAI: &str = "farai@nyamhunga-consulting.com";

    fn ics(method: &str, sequence: u32, attendee: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\nMETHOD:{method}\r\nBEGIN:VEVENT\r\nUID:budget-q1@zimfin.co.zw\r\nSEQUENCE:{sequence}\r\nDTSTAMP:20261205T070000Z\r\nDTSTART:20261208T120000Z\r\nSUMMARY:Q1 budget review\r\nORGANIZER:mailto:cfo@zimfin.co.zw\r\nATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:{attendee}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    }

    fn email(calendar: &str) -> Vec<u8> {
        format!(
            "X-Stamba-Recipient: {FARAI}\r\nReturn-Path: <cfo@zimfin.co.zw>\r\nReceived: from mail.lab.test\r\n\tby mail.lab.test with LMTP\r\n\tid EW1Q for <{FARAI}>\r\nReceived: from mx.zimfin.co.zw (mx.zimfin.co.zw [196.4.1.2])\r\n\tby mail.lab.test (Postfix) with ESMTPS id 4C39C2C91134\r\n\tfor <{FARAI}>; Sat, 05 Dec 2026 07:03:09 +0000 (UTC)\r\nReceived: from evil (Postfix) with ESMTP id FORGED1\r\nFrom: Chipo Moyo <CFO@zimfin.co.zw>\r\nTo: {FARAI}\r\nSubject: Invitation: Q1 budget review\r\nMIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nYou are invited.\r\n--b\r\nContent-Type: text/calendar; method=REQUEST; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n--b--\r\n",
            base64_lines(calendar)
        )
        .into_bytes()
    }

    fn base64_lines(text: &str) -> String {
        use base64ct::{Base64, Encoding as _};
        Base64::encode_string(text.as_bytes())
    }

    fn passing() -> Verdict {
        Verdict {
            spam: false,
            authenticated: true,
        }
    }

    #[test]
    fn reads_the_drop_file() {
        let calendar = ics("REQUEST", 0, FARAI);
        let dropped = Dropped::read(&email(&calendar)).unwrap();
        assert_eq!(dropped.recipient.as_str(), FARAI);
        assert_eq!(
            dropped.queue_id.as_deref(),
            Some("4C39C2C91134"),
            "ours, not the forged one"
        );
        assert_eq!(dropped.from.as_deref(), Some("cfo@zimfin.co.zw"));
        assert_eq!(dropped.calendar.as_deref(), Some(calendar.as_str()));
    }

    #[test]
    fn a_recipient_header_further_down_is_not_trusted() {
        let mut bytes = b"Subject: hi\r\n".to_vec();
        bytes.extend_from_slice(&email(&ics("REQUEST", 0, FARAI)));
        assert_eq!(Dropped::read(&bytes).unwrap_err(), DropError::NoRecipient);
    }

    #[test]
    fn screening_refuses_spam_unsigned_mail_and_strangers() {
        let invite = Invite::parse(&ics("REQUEST", 0, FARAI)).unwrap();
        let own = [FARAI.to_owned()];
        assert_eq!(screen(&invite, passing(), &own), Ok(()));
        let spam = Verdict {
            spam: true,
            ..passing()
        };
        assert_eq!(
            screen(&invite, spam, &own),
            Err(Outcome::NotAdded("Marked as spam".into()))
        );
        let unsigned = Verdict {
            authenticated: false,
            ..passing()
        };
        assert!(matches!(screen(&invite, unsigned, &own), Err(Outcome::NotAdded(_))));
        let stranger = ["mum@chiteshe.family".to_owned()];
        assert_eq!(
            screen(&invite, passing(), &stranger),
            Err(Outcome::NotAdded("Not listed as an attendee".into()))
        );
    }

    #[test]
    fn the_organiser_gets_no_copy_of_their_own_invite() {
        let invite = Invite::parse(&ics("REQUEST", 0, FARAI)).unwrap();
        let organiser = [FARAI.to_owned(), "cfo@zimfin.co.zw".to_owned()];
        assert!(matches!(
            screen(&invite, passing(), &organiser),
            Err(Outcome::Ignored(_))
        ));
    }

    #[test]
    fn an_alias_or_catch_all_of_the_mailbox_counts_as_listed() {
        let invite = Invite::parse(&ics("REQUEST", 0, "ops@mazowe-logistics.co.zw")).unwrap();
        let via_alias = [FARAI.to_owned(), "ops@mazowe-logistics.co.zw".to_owned()];
        assert_eq!(screen(&invite, passing(), &via_alias), Ok(()));
        let via_catch_all = [FARAI.to_owned(), "@mazowe-logistics.co.zw".to_owned()];
        assert_eq!(screen(&invite, passing(), &via_catch_all), Ok(()));
    }

    fn calendar_dir() -> (tempfile::TempDir, RadicaleDir, Address) {
        let root = tempfile::tempdir().unwrap();
        let dir = RadicaleDir::new(root.path());
        let mailbox: Address = FARAI.parse().unwrap();
        std::fs::create_dir_all(dir.personal(&mailbox)).unwrap();
        (root, dir, mailbox)
    }

    fn events(dir: &RadicaleDir, mailbox: &Address) -> Vec<String> {
        let mut found: Vec<String> = std::fs::read_dir(dir.personal(mailbox))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| !name.starts_with('.'))
            .collect();
        found.sort();
        found
    }

    #[test]
    fn request_update_repeat_and_cancel() {
        let (_root, dir, mailbox) = calendar_dir();
        let from = Some("cfo@zimfin.co.zw");
        let apply_ics = |method: &str, sequence: u32| {
            apply(
                &dir,
                &mailbox,
                &Invite::parse(&ics(method, sequence, FARAI)).unwrap(),
                from,
            )
            .unwrap()
        };

        assert_eq!(apply_ics("REQUEST", 0), Outcome::Added);
        let names = events(&dir, &mailbox);
        assert_eq!(names.len(), 1);
        let stored = std::fs::read_to_string(dir.personal(&mailbox).join(&names[0])).unwrap();
        assert!(!stored.contains("METHOD"));

        assert!(matches!(apply_ics("REQUEST", 0), Outcome::Ignored(_)), "a repeat");
        assert_eq!(apply_ics("REQUEST", 2), Outcome::Updated);
        assert!(
            matches!(apply_ics("REQUEST", 1), Outcome::Ignored(_)),
            "older than what we have"
        );
        assert_eq!(apply_ics("CANCEL", 3), Outcome::Cancelled);
        assert_eq!(events(&dir, &mailbox), Vec::<String>::new());
        assert!(matches!(apply_ics("CANCEL", 3), Outcome::Ignored(_)));
    }

    #[test]
    fn an_event_an_app_stored_first_is_updated_in_place() {
        let (_root, dir, mailbox) = calendar_dir();
        let theirs = dir.personal(&mailbox).join("from-thunderbird.ics");
        std::fs::write(&theirs, ics("REQUEST", 0, FARAI).replace("METHOD:REQUEST\r\n", "")).unwrap();

        let update = Invite::parse(&ics("REQUEST", 1, FARAI)).unwrap();
        assert_eq!(
            apply(&dir, &mailbox, &update, Some("cfo@zimfin.co.zw")).unwrap(),
            Outcome::Updated
        );
        assert_eq!(events(&dir, &mailbox), ["from-thunderbird.ics"]);
    }

    #[test]
    fn only_the_organisers_domain_may_change_or_cancel_an_event() {
        let (_root, dir, mailbox) = calendar_dir();
        let request = Invite::parse(&ics("REQUEST", 0, FARAI)).unwrap();
        assert_eq!(
            apply(&dir, &mailbox, &request, Some("cfo@zimfin.co.zw")).unwrap(),
            Outcome::Added
        );

        let cancel = Invite::parse(&ics("CANCEL", 1, FARAI)).unwrap();
        let outcome = apply(&dir, &mailbox, &cancel, Some("prankster@gmail.com")).unwrap();
        assert!(matches!(outcome, Outcome::NotAdded(_)));
        assert_eq!(events(&dir, &mailbox).len(), 1);

        let hijack = ics("REQUEST", 5, FARAI).replace("cfo@zimfin.co.zw", "boss@elsewhere.com");
        let outcome = apply(
            &dir,
            &mailbox,
            &Invite::parse(&hijack).unwrap(),
            Some("boss@elsewhere.com"),
        )
        .unwrap();
        assert!(matches!(outcome, Outcome::NotAdded(_)), "same UID, other organiser");
    }

    #[test]
    fn no_personal_calendar_means_not_added() {
        let root = tempfile::tempdir().unwrap();
        let dir = RadicaleDir::new(root.path());
        let invite = Invite::parse(&ics("REQUEST", 0, FARAI)).unwrap();
        assert!(matches!(
            apply(&dir, &FARAI.parse().unwrap(), &invite, None).unwrap(),
            Outcome::NotAdded(_)
        ));
    }
}

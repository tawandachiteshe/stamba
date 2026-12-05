//! Answers to meeting invites (HANDOFF §4, replies). Radicale doesn't do `CalDAV` scheduling, so
//! when someone accepts an invite in their calendar app only the stored event changes. The
//! dashboard reads the answer from the event and emails the organiser an iMIP reply, from the
//! person's address, as a calendar server with scheduling would.

use std::collections::HashMap;
use std::io;

use mail_send::mail_builder::MessageBuilder;
use mail_send::mail_builder::headers::content_type::ContentType;
use mail_send::mail_builder::mime::MimePart;

use super::ical::{self, Invite, Partstat};
use super::sharing::RadicaleDir;
use crate::mailserver::Address;

/// The stored events in `mailbox`'s Personal calendar with one of these UIDs, keyed by UID.
/// A UID that's missing was deleted in an app.
pub fn events(dir: &RadicaleDir, mailbox: &Address, uids: &[String]) -> io::Result<HashMap<String, String>> {
    let mut found = HashMap::new();
    let entries = match std::fs::read_dir(dir.personal(mailbox)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(found),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || !name.ends_with(".ics") || !entry.file_type()?.is_file() {
            continue;
        }
        // Radicale replaces files whole, so a read never sees half an event.
        let Ok(text) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        if let Ok(invite) = Invite::parse(&text)
            && uids.contains(&invite.uid)
        {
            found.insert(invite.uid, text);
        }
    }
    Ok(found)
}

/// One answer, ready to send.
#[derive(Debug, Clone)]
pub struct Answer {
    /// The attendee: the address the invite named.
    pub from: String,
    pub organizer: String,
    pub summary: Option<String>,
    pub partstat: Partstat,
    /// The `METHOD:REPLY` object.
    pub calendar: String,
}

impl Answer {
    /// The reply for `attendee`'s answer in a stored event, or `None` if the event lacks what a
    /// reply needs.
    #[must_use]
    pub fn from_event(stored: &str, attendee: &str, partstat: Partstat, organizer: &str, stamp: &str) -> Option<Self> {
        let calendar = ical::reply(stored, attendee, &partstat, stamp)?;
        Some(Self {
            from: attendee.to_owned(),
            organizer: organizer.to_owned(),
            summary: Invite::parse(stored).ok().and_then(|invite| invite.summary),
            partstat,
            calendar,
        })
    }

    /// `Accepted: Q1 budget review`, as calendar apps title answers.
    #[must_use]
    pub fn subject(&self) -> String {
        format!(
            "{}: {}",
            self.partstat.label(),
            self.summary.as_deref().unwrap_or("your invitation")
        )
    }

    fn sentence(&self) -> String {
        let verb = match self.partstat {
            Partstat::Accepted => "accepted",
            Partstat::Declined => "declined",
            Partstat::Tentative => "might attend",
            _ => "answered",
        };
        let what = self.summary.as_deref().unwrap_or("your invitation");
        format!("{} {verb}: {what}\r\n", self.from)
    }

    /// The message: a line for people and the reply for their calendar app (RFC 6047 §2.4).
    ///
    /// # Errors
    ///
    /// Fails only if the message can't be written to memory.
    pub fn to_bytes(&self, domain: &str) -> io::Result<Vec<u8>> {
        let calendar_type = ContentType::new("text/calendar")
            .attribute("method", "REPLY")
            .attribute("charset", "utf-8");
        MessageBuilder::new()
            .message_id(format!("answer-{}@{domain}", laravel::str::random(24)))
            .from(self.from.as_str())
            .to(self.organizer.as_str())
            .subject(self.subject())
            .body(MimePart::new(
                "multipart/alternative",
                vec![
                    MimePart::new("text/plain", self.sentence()),
                    MimePart::new(calendar_type, self.calendar.as_str()),
                ],
            ))
            .write_to_vec()
    }
}

/// A domain to put in Message-IDs: the attendee's.
#[must_use]
pub fn domain_of(address: &str) -> &str {
    address.rsplit_once('@').map_or("localhost", |(_, domain)| domain)
}

#[cfg(test)]
mod tests {
    use mail_parser::MessageParser;

    use super::*;

    const BEN: &str = "ben@mazowe-logistics.co.zw";

    fn stored(partstat: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\nBEGIN:VEVENT\r\nUID:stock-count@mazowe-logistics.co.zw\r\nSEQUENCE:1\r\nDTSTAMP:20261205T070000Z\r\nDTSTART;TZID=Africa/Harare:20261210T090000\r\nSUMMARY:Stock count\r\nORGANIZER;CN=Ana:mailto:ana@mazowe-logistics.co.zw\r\nATTENDEE;CN=Ben;PARTSTAT={partstat}:mailto:{BEN}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    }

    #[test]
    fn finds_followed_events_by_uid() {
        let root = tempfile::tempdir().unwrap();
        let dir = RadicaleDir::new(root.path());
        let mailbox: Address = BEN.parse().unwrap();
        std::fs::create_dir_all(dir.personal(&mailbox)).unwrap();
        std::fs::write(dir.personal(&mailbox).join("abc.ics"), stored("ACCEPTED")).unwrap();
        std::fs::write(dir.personal(&mailbox).join(".Radicale.props"), "{}").unwrap();

        let uids = ["stock-count@mazowe-logistics.co.zw".to_owned(), "gone@x".to_owned()];
        let found = events(&dir, &mailbox, &uids).unwrap();
        assert_eq!(found.len(), 1);
        assert!(found["stock-count@mazowe-logistics.co.zw"].contains("ACCEPTED"));

        let elsewhere: Address = "nobody@mazowe-logistics.co.zw".parse().unwrap();
        assert!(events(&dir, &elsewhere, &uids).unwrap().is_empty());
    }

    #[test]
    fn the_message_carries_the_reply_for_calendar_apps() {
        let answer = Answer::from_event(
            &stored("DECLINED"),
            BEN,
            Partstat::Declined,
            "ana@mazowe-logistics.co.zw",
            "20261205T080000Z",
        )
        .unwrap();
        let bytes = answer.to_bytes(domain_of(BEN)).unwrap();
        let message = MessageParser::default().parse(&bytes).unwrap();

        assert_eq!(message.subject(), Some("Declined: Stock count"));
        assert_eq!(
            message.from().and_then(|f| f.first()).and_then(|a| a.address()),
            Some(BEN)
        );
        let calendar = message
            .parts()
            .find(|part| part.is_content_type("text", "calendar"))
            .unwrap();
        let reply = Invite::parse(&calendar.text().unwrap()).unwrap();
        assert_eq!(reply.method, ical::Method::Other("REPLY".into()));
        assert_eq!(reply.sequence, 1);
        assert_eq!(
            ical::answer_of(&calendar.text().unwrap(), &[BEN.to_owned()]),
            Some((BEN.to_owned(), Partstat::Declined))
        );
    }
}

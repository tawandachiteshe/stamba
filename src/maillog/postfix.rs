//! Postfix lines in DMS's `mail.log`, one event per line. A message is followed by its queue ID
//! across several lines and processes (smtpd, cleanup, qmgr, lmtp/smtp), so the events are
//! joined later, by [`crate::maillog::store`].

use laravel::time::Timestamp;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A message entered the queue: over SMTP (`client=`), or handed in locally (`pickup`).
    Started {
        queue_id: String,
        at: Timestamp,
        /// `host[ip]` as Postfix wrote it; `None` for local pickup.
        client: Option<String>,
        /// Set when the sender signed in (submission): the message is going out.
        sasl_username: Option<String>,
    },
    /// Logged by the `header_checks` INFO rule DMS is set up with (`deploy/dms`).
    Subject {
        queue_id: String,
        at: Timestamp,
        subject: String,
    },
    Queued {
        queue_id: String,
        at: Timestamp,
        sender: String,
        size: u64,
    },
    Attempt {
        queue_id: String,
        at: Timestamp,
        recipient: String,
        relay: String,
        status: AttemptStatus,
        /// `dsn=` plus the reply in brackets: `2.0.0 250 2.0.0 <carol@lab.test> ... Saved`.
        reply: String,
    },
    /// Refused after the message was received, by a milter (Rspamd): spam, virus, policy.
    MilterRejected {
        queue_id: String,
        at: Timestamp,
        reply: String,
        sender: String,
        recipient: String,
    },
    /// Refused before it got a queue ID, at `RCPT`: unknown user, blocked sender, bad HELO.
    Refused {
        at: Timestamp,
        client: String,
        reply: String,
        sender: String,
        recipient: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttemptStatus {
    Sent,
    Deferred,
    Bounced,
    /// Gave up after the maximum queue lifetime.
    Expired,
}

/// `None` for lines that don't describe a message.
#[must_use]
pub fn event(line: &str) -> Option<Event> {
    let (stamp, rest) = line.split_once(' ')?;
    let (_, rest) = rest.split_once(" postfix/")?;
    let (process, message) = rest.split_once("]: ")?;
    let process = process.split('[').next()?;
    let at: Timestamp = stamp.parse().ok()?;

    if let Some(reject) = message.strip_prefix("NOQUEUE: reject: RCPT from ") {
        let (client, rest) = reject.split_once(": ")?;
        let (reply, envelope) = rest.split_once("; ")?;
        return Some(Event::Refused {
            at,
            client: client.to_owned(),
            reply: reply.to_owned(),
            sender: angle(envelope, "from=")?,
            recipient: angle(envelope, "to=")?,
        });
    }

    let (queue_id, body) = message.split_once(": ")?;
    if !is_queue_id(queue_id) {
        return None;
    }
    let queue_id = queue_id.to_owned();

    if let Some(client) = body.strip_prefix("client=") {
        let mut fields = client.split(", ");
        let client = fields.next()?.to_owned();
        let sasl_username = fields
            .find_map(|field| field.strip_prefix("sasl_username="))
            .map(str::to_owned);
        return Some(Event::Started {
            queue_id,
            at,
            client: Some(client),
            sasl_username,
        });
    }
    if process.ends_with("pickup") && body.starts_with("uid=") {
        return Some(Event::Started {
            queue_id,
            at,
            client: None,
            sasl_username: None,
        });
    }
    if let Some(header) = body.strip_prefix("info: header Subject: ") {
        let (before_envelope, _) = header.split_once("; from=<")?;
        let (subject, _) = before_envelope.rsplit_once(" from ")?;
        return Some(Event::Subject {
            queue_id,
            at,
            subject: subject.to_owned(),
        });
    }
    if let Some(reject) = body.strip_prefix("milter-reject: ") {
        let (_, rest) = reject.split_once("]: ")?;
        let (reply, envelope) = rest.split_once("; ")?;
        return Some(Event::MilterRejected {
            queue_id,
            at,
            reply: reply.to_owned(),
            sender: angle(envelope, "from=")?,
            recipient: angle(envelope, "to=")?,
        });
    }
    if process.ends_with("qmgr") && body.starts_with("from=<") {
        let sender = angle(body, "from=")?;
        let size = field(body, "size=")?.parse().ok()?;
        return Some(Event::Queued {
            queue_id,
            at,
            sender,
            size,
        });
    }
    if body.starts_with("to=<") {
        let status_text = field(body, "status=")?;
        let (status, reply_text) = status_text.split_once(' ').unwrap_or((status_text, ""));
        let status = match status {
            "sent" => AttemptStatus::Sent,
            "deferred" => AttemptStatus::Deferred,
            "bounced" => AttemptStatus::Bounced,
            "expired" => AttemptStatus::Expired,
            _ => return None,
        };
        let reply_text = reply_text
            .strip_prefix('(')
            .and_then(|t| t.strip_suffix(')'))
            .unwrap_or(reply_text);
        let dsn = field(body, "dsn=").unwrap_or_default();
        return Some(Event::Attempt {
            queue_id,
            at,
            recipient: angle(body, "to=")?,
            relay: field(body, "relay=")?.to_owned(),
            status,
            reply: format!("{dsn} {reply_text}").trim().to_owned(),
        });
    }
    None
}

/// Postfix's short queue IDs are upper-case hex (long ones, base 52 with a `z`, are not used by DMS).
fn is_queue_id(value: &str) -> bool {
    (6..=16).contains(&value.len()) && value.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase())
}

/// `name=value` from a `, `-separated list; the last field runs to the end of the line.
fn field<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let start = text.find(name)? + name.len();
    let rest = &text[start..];
    // status= carries the reply text, which may itself contain ", ".
    if name == "status=" {
        return Some(rest);
    }
    Some(rest.split(", ").next().unwrap_or(rest))
}

/// The address inside `name=<...>`; empty for the null sender `<>`.
fn angle(text: &str, name: &str) -> Option<String> {
    let start = text.find(&format!("{name}<"))? + name.len() + 1;
    let end = text[start..].find('>')? + start;
    Some(text[start..end].to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/mail.log");

    fn events() -> Vec<Event> {
        FIXTURE.lines().filter_map(event).collect()
    }

    #[test]
    fn follows_a_delivered_message_through_its_lines() {
        let mine: Vec<Event> = events()
            .into_iter()
            .filter(|e| match e {
                Event::Started { queue_id, .. }
                | Event::Subject { queue_id, .. }
                | Event::Queued { queue_id, .. }
                | Event::Attempt { queue_id, .. } => queue_id == "CFBCD2C788D7",
                _ => false,
            })
            .collect();

        assert!(
            matches!(&mine[0], Event::Started { client: Some(c), sasl_username: None, .. } if c == "unknown[172.19.0.1]")
        );
        assert!(matches!(&mine[1], Event::Subject { subject, .. } if subject == "Fixture: quarterly report"));
        assert!(matches!(&mine[2], Event::Queued { sender, size: 318, .. } if sender == "fixture.sender@gmail.com"));
        let Event::Attempt {
            recipient,
            status,
            reply,
            relay,
            ..
        } = &mine[3]
        else {
            panic!("{:?}", mine[3])
        };
        assert_eq!((recipient.as_str(), *status), ("carol@lab.test", AttemptStatus::Sent));
        assert_eq!(relay, "mail.lab.test[/var/run/dovecot/lmtp]");
        assert!(reply.starts_with("2.0.0 250 2.0.0 <carol@lab.test>"));
    }

    #[test]
    fn reads_rejections_before_and_after_the_queue() {
        let all = events();
        assert!(all.iter().any(|e| matches!(e,
            Event::Refused { recipient, reply, .. }
                if recipient == "nobody-here@lab.test" && reply.starts_with("550 5.1.1")
        )));
        assert!(all.iter().any(|e| matches!(e,
            Event::MilterRejected { queue_id, reply, .. }
                if queue_id == "A8EF92C788E4" && reply == "5.7.1 Gtube pattern"
        )));
    }

    #[test]
    fn reads_signed_in_submissions_local_pickups_and_bounces() {
        let all = events();
        assert!(all.iter().any(|e| matches!(e,
            Event::Started { queue_id, sasl_username: Some(user), .. } if queue_id == "12A382C6CCBE" && user == "dan@shop.test"
        )));
        assert!(all.iter().any(|e| matches!(e,
            Event::Started { queue_id, client: None, .. } if queue_id == "06D412C78896"
        )));
        assert!(all.iter().any(|e| matches!(e,
            Event::Attempt { queue_id, status: AttemptStatus::Bounced, reply, .. }
                if queue_id == "06D412C78896" && reply.contains("Host or domain name not found")
        )));
    }

    #[test]
    fn reads_a_deferred_attempt_to_another_server() {
        // Postfix's documented smtp(8) form; the lab has no route out to try it for real.
        let line = "2026-12-04T09:52:10.100000+00:00 mail postfix/smtp[812]: 4QMP7C1HK2Z5: to=<farai@outlook.com>, relay=outlook-com.olc.protection.outlook.com[52.101.68.20]:25, delay=1.2, delays=0.1/0/0.6/0.5, dsn=4.7.500, status=deferred (host outlook-com.olc.protection.outlook.com[52.101.68.20] said: 451 4.7.500 Server busy. Please try again later, from [116.203.48.17] (in reply to RCPT TO command))";

        assert_eq!(event(line), None, "long queue IDs are not used by DMS");
        let short = line.replace("4QMP7C1HK2Z5", "4C1A2B3C4D5E");
        let Some(Event::Attempt {
            status,
            reply,
            recipient,
            ..
        }) = event(&short)
        else {
            panic!()
        };
        assert_eq!(
            (status, recipient.as_str()),
            (AttemptStatus::Deferred, "farai@outlook.com")
        );
        assert!(reply.starts_with("4.7.500 host outlook-com"));
        assert!(reply.ends_with("(in reply to RCPT TO command)"));
    }

    #[test]
    fn subjects_may_contain_from() {
        let line = "2026-12-04T12:13:46.853201+00:00 mail postfix/cleanup[1179]: CFBCD2C788D7: info: header Subject: Greetings from Harare from unknown[172.19.0.1]; from=<a@b.c> to=<d@e.f> proto=ESMTP helo=<x>";

        assert!(matches!(event(line), Some(Event::Subject { subject, .. }) if subject == "Greetings from Harare"));
    }

    #[test]
    fn ignores_other_lines() {
        for line in [
            "",
            "2026-12-04T12:13:47.673441+00:00 mail postfix/qmgr[1108]: CFBCD2C788D7: removed",
            "2026-12-04T12:13:46.853211+00:00 mail postfix/cleanup[1179]: CFBCD2C788D7: message-id=<>",
            "2026-12-04T12:13:47.651253+00:00 mail postfix/smtpd[1166]: disconnect from unknown[172.19.0.1] ehlo=1",
            "2026-12-04T12:01:16.332274+00:00 mail dovecot: imap-login: Logged in: user=<a@b.c>",
        ] {
            assert_eq!(event(line), None, "{line}");
        }
    }
}

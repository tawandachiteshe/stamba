//! Writing mail: what the form starts with, and the message it becomes. Plain text only.

use std::fmt::Write as _;
use std::io;

use laravel::time::Timestamp;
use mail_parser::{Message, MessageParser};
use mail_send::mail_builder::MessageBuilder;
use mail_send::mail_builder::headers::address::Address as Header;
use serde::Serialize;

use super::message::{self, Attachment, Person};
use crate::mailserver::Address;

/// Earlier messages a reply names; mail apps thread by the last few.
const MAX_REFERENCES: usize = 20;

/// What the compose form starts with.
#[derive(Debug, Default, Serialize)]
pub struct Prefill {
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub text: String,
    /// Files of the forwarded message or draft, kept unless the person removes them.
    pub attachments: Vec<Attachment>,
}

/// To whoever wrote it, or with `all` to everyone on it but `me`. Replying to your own message
/// writes to the people it went to.
#[must_use]
pub fn reply(raw: &[u8], me: &Address, all: bool) -> Prefill {
    let message = parse(raw);
    let not_me = |person: &Person| !person.address.eq_ignore_ascii_case(me.as_str());
    let from = message::people(message.from());
    let original_to = message::people(message.to());
    let mine = !from.is_empty() && !from.iter().any(not_me);
    let mut to = if mine {
        original_to.clone()
    } else {
        let reply_to = message::people(message.reply_to());
        if reply_to.is_empty() { from.clone() } else { reply_to }
    };
    let mut cc = Vec::new();
    if all {
        let others = if mine { Vec::new() } else { original_to };
        for person in others.into_iter().chain(message::people(message.cc())) {
            let known = |list: &[Person]| list.iter().any(|p| p.address.eq_ignore_ascii_case(&person.address));
            if not_me(&person) && !known(&to) && !known(&cc) {
                cc.push(person);
            }
        }
        if to.iter().any(not_me) {
            to.retain(not_me);
        }
    }
    let mut text = String::from("\n\n");
    let _ = writeln!(text, "On {}, {} wrote:", sent_at(&message), list(&from));
    for line in body(&message).lines() {
        text.push_str(if line.starts_with('>') || line.is_empty() {
            ">"
        } else {
            "> "
        });
        text.push_str(line);
        text.push('\n');
    }
    Prefill {
        to: list(&to),
        cc: list(&cc),
        subject: prefixed("Re:", &["re:"], &message),
        text,
        ..Prefill::default()
    }
}

#[must_use]
pub fn forward(raw: &[u8]) -> Prefill {
    let message = parse(raw);
    Prefill {
        subject: prefixed("Fwd:", &["fwd:", "fw:"], &message),
        text: format!(
            "\n\n---------- Forwarded message ----------\nFrom: {}\nSent: {}\nTo: {}\nSubject: {}\n\n{}",
            list(&message::people(message.from())),
            sent_at(&message),
            list(&message::people(message.to())),
            message.subject().unwrap_or_default(),
            body(&message),
        ),
        attachments: message::attachments(&message),
        ..Prefill::default()
    }
}

#[must_use]
pub fn draft(raw: &[u8]) -> Prefill {
    let message = parse(raw);
    Prefill {
        to: list(&message::people(message.to())),
        cc: list(&message::people(message.cc())),
        bcc: list(&message::people(message.bcc())),
        subject: message.subject().unwrap_or_default().to_owned(),
        text: body(&message),
        attachments: message::attachments(&message),
    }
}

/// The conversation a message belongs to, so mail apps keep it together.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Thread {
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
}

impl Thread {
    /// For an answer to `raw`.
    #[must_use]
    pub fn answering(raw: &[u8]) -> Self {
        let message = parse(raw);
        let mut thread = Self::of(raw);
        thread.in_reply_to = message.message_id().map(str::to_owned);
        thread.references.extend(thread.in_reply_to.clone());
        let extra = thread.references.len().saturating_sub(MAX_REFERENCES);
        thread.references.drain(..extra);
        thread
    }

    /// The one `raw` itself is in, for a draft.
    #[must_use]
    pub fn of(raw: &[u8]) -> Self {
        let message = parse(raw);
        Self {
            in_reply_to: message
                .in_reply_to()
                .and_then(|ids| ids.iter().next().map(str::to_owned)),
            references: message
                .references()
                .map_or_default(|ids| ids.iter().map(str::to_owned).collect()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct File {
    pub name: String,
    pub content_type: String,
    pub contents: Vec<u8>,
}

/// A message ready to send or keep.
#[derive(Debug, Clone)]
pub struct Letter {
    pub id: String,
    pub at: Timestamp,
    pub from: Person,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    pub bcc: Vec<Person>,
    pub subject: String,
    pub text: String,
    pub thread: Thread,
    pub files: Vec<File>,
}

impl Letter {
    pub fn recipients(&self) -> impl Iterator<Item = &Person> {
        self.to.iter().chain(&self.cc).chain(&self.bcc)
    }

    /// What goes to the recipients: Bcc is left out.
    pub fn to_send(&self) -> io::Result<Vec<u8>> {
        self.write(false)
    }

    /// The owner's own copy, which remembers Bcc.
    pub fn to_keep(&self) -> io::Result<Vec<u8>> {
        self.write(true)
    }

    fn write(&self, bcc: bool) -> io::Result<Vec<u8>> {
        let subject = one_line(&self.subject);
        let mut message = MessageBuilder::new()
            .message_id(self.id.as_str())
            .date(self.at.as_second())
            .from(header(&self.from))
            .subject(subject.as_str())
            .text_body(self.text.as_str());
        if !self.to.is_empty() {
            message = message.to(headers(&self.to));
        }
        if !self.cc.is_empty() {
            message = message.cc(headers(&self.cc));
        }
        if bcc && !self.bcc.is_empty() {
            message = message.bcc(headers(&self.bcc));
        }
        if let Some(id) = &self.thread.in_reply_to {
            message = message.in_reply_to(id.as_str());
        }
        if !self.thread.references.is_empty() {
            message = message.references(self.thread.references.as_slice());
        }
        for file in &self.files {
            message = message.attachment(file.content_type.as_str(), file.name.as_str(), file.contents.as_slice());
        }
        message.write_to_vec()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0} isn't an email address")]
pub struct BadRecipient(pub String);

/// Reads a To, Cc or Bcc box: `Tendai <tendai@x.com>, rudo@y.com`.
pub fn recipients(typed: &str) -> Result<Vec<Person>, BadRecipient> {
    let typed = one_line(typed).replace(';', ",");
    let typed = typed.trim().trim_end_matches([',', ' ']);
    if typed.is_empty() {
        return Ok(Vec::new());
    }
    let header = format!("To: {typed}\r\n\r\n");
    let message = parse(header.as_bytes());
    let mut people = Vec::new();
    for mailbox in message.to().iter().flat_map(mail_parser::AddressList::mailboxes) {
        let address = mailbox.address().unwrap_or_default();
        if address.parse::<Address>().is_err() {
            return Err(BadRecipient(
                [address, mailbox.name().unwrap_or_default()]
                    .into_iter()
                    .find(|text| !text.is_empty())
                    .unwrap_or(typed)
                    .to_owned(),
            ));
        }
        people.push(Person {
            name: mailbox.name().map(str::to_owned).filter(|name| !name.is_empty()),
            address: address.to_owned(),
        });
    }
    if people.is_empty() {
        return Err(BadRecipient(typed.to_owned()));
    }
    Ok(people)
}

fn parse(raw: &[u8]) -> Message<'_> {
    MessageParser::default().parse(raw).unwrap_or_default()
}

/// The text, or the HTML turned into text.
fn body(message: &Message<'_>) -> String {
    let text = message.text_bodies().collect::<Vec<_>>().join("\n");
    text.replace("\r\n", "\n").trim_end().to_owned()
}

fn sent_at(message: &Message<'_>) -> String {
    message
        .date()
        .and_then(|date| Timestamp::from_second(date.to_timestamp()).ok())
        .map_or_else(
            || "an unknown date".to_owned(),
            |at| at.strftime("%-d %b %Y at %H:%M UTC").to_string(),
        )
}

fn prefixed(prefix: &str, already: &[&str], message: &Message<'_>) -> String {
    let subject = message.subject().unwrap_or_default();
    let lower = subject.to_lowercase();
    if already.iter().any(|known| lower.starts_with(known)) {
        subject.to_owned()
    } else {
        format!("{prefix} {subject}").trim_end().to_owned()
    }
}

/// People as [`recipients`] reads them back.
fn list(people: &[Person]) -> String {
    people
        .iter()
        .map(|person| match &person.name {
            Some(name) => {
                let name = one_line(name).replace(['"', '\\', ';'], "");
                if name.chars().all(|c| c.is_alphanumeric() || c == ' ') {
                    format!("{name} <{}>", person.address)
                } else {
                    format!("\"{name}\" <{}>", person.address)
                }
            }
            None => person.address.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Line breaks would start a new header.
fn one_line(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

fn header(person: &Person) -> Header<'_> {
    Header::new_address(person.name.as_deref(), person.address.as_str())
}

fn headers(people: &[Person]) -> Header<'_> {
    Header::new_list(people.iter().map(header).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASKED: &str = concat!(
        "Message-ID: <2@x>\r\nReferences: <1@x>\r\nFrom: \"Moyo, Tendai\" <tendai@x.test>\r\n",
        "To: rudo@k.test, Chipo <chipo@k.test>\r\nCc: tendai@x.test, farai@y.test\r\n",
        "Date: Mon, 07 Dec 2026 12:00:00 +0200\r\nSubject: Order\r\n\r\nReady?\r\n> earlier\r\n",
    );

    fn rudo() -> Address {
        "rudo@k.test".parse().unwrap()
    }

    #[test]
    fn replies_go_to_the_writer_and_reply_all_to_everyone_else_once() {
        let one = reply(ASKED.as_bytes(), &rudo(), false);
        assert_eq!(one.to, "\"Moyo, Tendai\" <tendai@x.test>");
        assert_eq!((one.cc.as_str(), one.subject.as_str()), ("", "Re: Order"));
        assert!(one.text.contains("On 7 Dec 2026 at 10:00 UTC, "));
        assert!(one.text.ends_with("> Ready?\n>> earlier\n"), "{}", one.text);

        let all = reply(ASKED.as_bytes(), &rudo(), true);
        assert_eq!(all.cc, "Chipo <chipo@k.test>, farai@y.test");
    }

    #[test]
    fn replying_to_your_own_message_writes_to_its_recipients() {
        let tendai = "tendai@x.test".parse().unwrap();
        assert_eq!(
            reply(ASKED.as_bytes(), &tendai, false).to,
            "rudo@k.test, Chipo <chipo@k.test>"
        );
    }

    #[test]
    fn an_answer_joins_the_conversation() {
        let thread = Thread::answering(ASKED.as_bytes());
        assert_eq!(thread.in_reply_to.as_deref(), Some("2@x"));
        assert_eq!(thread.references, ["1@x", "2@x"]);
    }

    #[test]
    fn reads_recipients_the_way_people_type_them() {
        let typed = "\"Moyo, Tendai\" <tendai@x.test>; rudo@k.test,";
        let people = recipients(typed).unwrap();
        assert_eq!(people.len(), 2);
        assert_eq!(people[0].name.as_deref(), Some("Moyo, Tendai"));
        assert_eq!(recipients(" ").unwrap(), []);
        assert_eq!(recipients("rudo@k.test, tendai").unwrap_err().0, "tendai");
        assert!(recipients("rudo@").is_err());
    }

    #[test]
    fn a_letter_hides_bcc_from_recipients_and_survives_as_a_draft() {
        let letter = Letter {
            id: "9@k.test".into(),
            at: Timestamp::from_second(1_796_637_600).unwrap(),
            from: Person {
                name: Some("Rudo".into()),
                address: "rudo@k.test".into(),
            },
            to: recipients("Moyo <tendai@x.test>").unwrap(),
            cc: Vec::new(),
            bcc: recipients("boss@k.test").unwrap(),
            subject: "Hi\r\nX-Evil: yes".into(),
            text: "Héllo\r\nthere".into(),
            thread: Thread::answering(ASKED.as_bytes()),
            files: vec![File {
                name: "a.txt".into(),
                content_type: "text/plain".into(),
                contents: b"file".to_vec(),
            }],
        };
        let sent = String::from_utf8(letter.to_send().unwrap()).unwrap();
        assert!(!sent.contains("boss@") && !sent.contains("\nX-Evil"));

        let kept = letter.to_keep().unwrap();
        let again = draft(&kept);
        assert_eq!(
            (again.to.as_str(), again.bcc.as_str()),
            ("Moyo <tendai@x.test>", "boss@k.test")
        );
        assert_eq!(again.text, "Héllo\nthere");
        assert_eq!(again.attachments[0].name, "a.txt");
        assert_eq!(Thread::of(&kept), letter.thread);
    }
}

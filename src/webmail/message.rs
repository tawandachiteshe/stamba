//! Reading a raw email into what the webmail pages show.

use std::collections::HashMap;

use base64ct::{Base64, Encoding};
use laravel::time::Timestamp;
use mail_parser::{AddressList, Message, MessageParser, MessagePart};
use serde::Serialize;

use super::compose::File;
use super::html::{self, Cleaned};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Person {
    pub name: Option<String>,
    pub address: String,
}

/// One line of a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub uid: u32,
    pub from: Vec<Person>,
    pub to: Vec<Person>,
    pub subject: Option<String>,
    pub at: Option<Timestamp>,
    pub unread: bool,
    pub answered: bool,
    pub attachments: bool,
}

impl Summary {
    /// From the header fields [`super::imap::SUMMARY_FIELDS`] names.
    #[must_use]
    pub fn parse(uid: u32, header: &[u8], at: Option<Timestamp>, unread: bool, answered: bool) -> Self {
        let message = MessageParser::default().parse(header).unwrap_or_default();
        Self {
            uid,
            from: people(message.from()),
            to: people(message.to()),
            subject: message.subject().map(str::to_owned),
            at,
            unread,
            answered,
            // Told from the type alone; opening each message to be sure would be slow.
            attachments: message.is_content_type("multipart", "mixed"),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Attachment {
    /// Its place in the message, which the download link names.
    pub index: usize,
    pub name: String,
    pub size: usize,
}

/// An opened email. HTML is served on its own, see [`cleaned_html`].
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    pub subject: Option<String>,
    pub from: Vec<Person>,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    pub at: Option<Timestamp>,
    /// Set when there is no HTML.
    pub text: Option<String>,
    pub remote_pictures: bool,
    pub attachments: Vec<Attachment>,
}

#[must_use]
pub fn open(raw: &[u8]) -> Opened {
    let message = MessageParser::default().parse(raw).unwrap_or_default();
    let cleaned = clean(&message, false);
    Opened {
        subject: message.subject().map(str::to_owned),
        from: people(message.from()),
        to: people(message.to()),
        cc: people(message.cc()),
        at: message
            .date()
            .and_then(|date| Timestamp::from_second(date.to_timestamp()).ok()),
        text: cleaned
            .is_none()
            .then(|| message.text_bodies().collect::<Vec<_>>().join("\n")),
        remote_pictures: cleaned.is_some_and(|cleaned| cleaned.remote_pictures),
        attachments: attachments(&message),
    }
}

/// The files people see. Pictures already shown in the text aren't listed again.
pub(super) fn attachments(message: &Message<'_>) -> Vec<Attachment> {
    let source = html_source(message).unwrap_or_default();
    message
        .attachments()
        .enumerate()
        .filter(|(_, part)| {
            part.content_id()
                .is_none_or(|id| !is_picture(part) || !source.contains(&format!("cid:{id}")))
        })
        .map(|(index, part)| Attachment {
            index,
            name: file_name(&part),
            size: part.decoded_len(),
        })
        .collect()
}

/// The email's HTML, safe to show; `None` when it is plain text.
#[must_use]
pub fn cleaned_html(raw: &[u8], show_remote: bool) -> Option<Cleaned> {
    clean(&MessageParser::default().parse(raw)?, show_remote)
}

#[must_use]
pub fn file(raw: &[u8], index: usize) -> Option<File> {
    let message = MessageParser::default().parse(raw)?;
    let part = message.attachments().nth(index)?;
    Some(File {
        name: file_name(&part),
        content_type: Some(content_type(&part))
            .filter(|kind| kind.len() > 1)
            .unwrap_or_else(|| "application/octet-stream".to_owned()),
        contents: part.decoded().into_owned(),
    })
}

fn clean(message: &Message<'_>, show_remote: bool) -> Option<Cleaned> {
    let source = html_source(message)?;
    let inline: HashMap<String, String> = message
        .attachments()
        .filter(is_picture)
        .filter_map(|part| {
            let id = part.content_id()?;
            let data = Base64::encode_string(&part.decoded());
            Some((id.to_owned(), format!("data:{};base64,{data}", content_type(&part))))
        })
        .collect();
    Some(html::clean(&source, inline, show_remote))
}

fn html_source(message: &Message<'_>) -> Option<String> {
    let parts: Vec<String> = message
        .html_body()
        .filter(|part| part.is_content_type("text", "html"))
        .filter_map(|part| part.text().map(std::borrow::Cow::into_owned))
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

fn content_type(part: &MessagePart<'_>) -> String {
    part.content_type()
        .map_or_default(|kind| format!("{}/{}", kind.ctype(), kind.subtype().unwrap_or_default()).to_ascii_lowercase())
}

fn is_picture(part: &MessagePart<'_>) -> bool {
    html::PICTURES.contains(&content_type(part).as_str())
}

fn file_name(part: &MessagePart<'_>) -> String {
    part.attachment_name().and_then(safe_name).unwrap_or_else(|| {
        if part.is_message() {
            "message.eml".to_owned()
        } else {
            "attachment".to_owned()
        }
    })
}

/// Only the last part of a path, without control characters: the sender chose this name.
#[must_use]
pub fn safe_name(name: &str) -> Option<String> {
    let name: String = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

pub(super) fn people(list: Option<AddressList<'_>>) -> Vec<Person> {
    list.map_or_default(|list| {
        list.mailboxes()
            .filter_map(|mailbox| {
                Some(Person {
                    name: mailbox.name().map(str::to_owned).filter(|name| !name.is_empty()),
                    address: mailbox.address()?.to_owned(),
                })
            })
            .collect()
    })
}

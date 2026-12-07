//! Writing mail: the form, sending it, and keeping it as a draft.

use std::time::Duration;

use laravel::config::Section;
use laravel::http::UploadedFile;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};
use serde::{Deserialize, Serialize};

use super::{failed, signed_in};
use crate::config::mailserver::{MailServer, Webmail};
use crate::models::Mailbox;
use crate::submission::{self, Envelope, SubmitError};
use crate::webmail::Login;
use crate::webmail::compose::{self, File, Letter, Prefill, Thread};
use crate::webmail::imap::{MailStore, Place, StoreError};
use crate::webmail::message::{self, Person};

/// For each step of handing the message over; a large one takes a while.
const SUBMIT_TIMEOUT: Duration = Duration::from_secs(30);
/// A mailbox may reach this many an hour, so more in one message would always be refused.
const MAX_RECIPIENTS: usize = crate::mailserver::senders::MAILBOX_PER_HOUR as usize;

/// What a letter starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    #[default]
    New,
    Reply,
    ReplyAll,
    Forward,
    Draft,
}

#[laravel::query]
pub struct Starting {
    start: Option<Start>,
    folder: Option<String>,
    uid: Option<u32>,
}

pub async fn create(
    session: Session,
    Query(starting): Query<Starting>,
    mail: Inject<dyn MailStore>,
    webmail: Section<Webmail>,
) -> laravel::Result<Response> {
    let login = signed_in(&session)?;
    let mut start = starting.start.unwrap_or_default();
    let source = match (start, starting.folder, starting.uid) {
        (Start::New, ..) | (_, None, _) | (_, _, None) => None,
        (_, Some(folder), Some(uid)) => Some(Place { folder, uid }),
    };
    let (folders, letter) = match &source {
        None => {
            start = Start::New;
            match mail.folders(&login).await {
                Ok(folders) => (folders, Prefill::default()),
                Err(error) => return failed(&session, &error),
            }
        }
        Some(place) => {
            let (folders, raw) = match mail.open(&login, &place.folder, place.uid).await {
                Ok(Some(found)) => found,
                Ok(None) => return Err(laravel::abort(404)),
                Err(error) => return failed(&session, &error),
            };
            let letter = match start {
                Start::New => Prefill::default(),
                Start::Reply => compose::reply(&raw, &login.address, false),
                Start::ReplyAll => compose::reply(&raw, &login.address, true),
                Start::Forward => compose::forward(&raw),
                Start::Draft => compose::draft(&raw),
            };
            (folders, letter)
        }
    };
    Ok(inertia::render(
        "Webmail/Compose",
        props! {
            mailbox => login.address.to_string(),
            folders => folders,
            start => start,
            source => source,
            letter => letter,
            maxFileBytes => webmail.max_file_bytes(),
        },
    )
    .into_response())
}

#[laravel::input]
#[validate(anyone)]
pub struct Form {
    #[serde(default)]
    start: Start,
    folder: Option<String>,
    uid: Option<u32>,
    to: Option<String>,
    cc: Option<String>,
    bcc: Option<String>,
    subject: Option<String>,
    text: Option<String>,
    /// Which files of the forwarded message or draft stay.
    #[serde(default)]
    keep: Vec<usize>,
    #[serde(default)]
    files: Vec<UploadedFile>,
}

impl Form {
    fn source(&self) -> Option<Place> {
        match (self.start, &self.folder, self.uid) {
            (Start::New, ..) => None,
            (_, Some(folder), Some(uid)) => Some(Place {
                folder: folder.clone(),
                uid,
            }),
            _ => None,
        }
    }

    /// The draft this replaces.
    fn draft(&self) -> Option<Place> {
        self.source().filter(|_| self.start == Start::Draft)
    }

    fn answers(&self) -> Option<Place> {
        self.source()
            .filter(|_| matches!(self.start, Start::Reply | Start::ReplyAll))
    }
}

/// Sends it.
pub async fn store(
    session: Session,
    mail: Inject<dyn MailStore>,
    server: Section<MailServer>,
    webmail: Section<Webmail>,
    form: ValidRequest<Form>,
) -> laravel::Result<Response> {
    let login = signed_in(&session)?;
    let letter = match write(&login, &form, &*mail).await? {
        Ok(letter) => letter,
        Err(error) => return failed(&session, &error),
    };
    let count = letter.recipients().count();
    if count == 0 {
        invalid!(to => "Add at least one person to send it to.");
    }
    if count > MAX_RECIPIENTS {
        invalid!(to => format!("One message can go to {MAX_RECIPIENTS} people at most; this has {count}."));
    }
    let body = letter.to_send()?;
    let copy = letter.to_keep()?;
    check_size(&copy, &webmail)?;

    let envelope = Envelope {
        from: login.address.as_str(),
        to: letter.recipients().map(|person| person.address.as_str()).collect(),
    };
    let smtp = server.submission(SUBMIT_TIMEOUT);
    if let Err(error) =
        submission::submit_raw(&smtp, login.address.as_str(), login.password.expose(), &envelope, &body).await
    {
        tracing::warn!(%error, "webmail message not sent");
        invalid!(send => not_sent(&error));
    }

    // It has gone out: from here nothing may look like a failure to send, or people send twice.
    let status = match mail.sent(&login, &copy, form.answers(), form.draft()).await {
        Ok(()) => "Message sent.",
        Err(error) => {
            tracing::warn!(%error, "sent webmail message not filed");
            "Message sent, but no copy could be saved in Sent."
        }
    };
    Ok(Redirect::to("/").with("status", status).into_response())
}

pub mod drafts {
    use super::*;

    /// Keeps it in Drafts, in place of the draft it came from.
    pub async fn store(
        session: Session,
        mail: Inject<dyn MailStore>,
        webmail: Section<Webmail>,
        form: ValidRequest<Form>,
    ) -> laravel::Result<Response> {
        let login = signed_in(&session)?;
        let letter = match write(&login, &form, &*mail).await? {
            Ok(letter) => letter,
            Err(error) => return failed(&session, &error),
        };
        let copy = letter.to_keep()?;
        check_size(&copy, &webmail)?;
        let place = match mail.save_draft(&login, &copy, &letter.id, form.draft()).await {
            Ok(place) => place,
            Err(StoreError::WrongPassword) => return failed(&session, &StoreError::WrongPassword),
            Err(error) => {
                tracing::warn!(%error, "webmail draft not saved");
                invalid!(send => "The draft wasn't saved: the mail server isn't answering. Try again in a minute.");
            }
        };
        Ok(Redirect::to("/compose")
            .with_query([
                ("start", "draft"),
                ("folder", &place.folder),
                ("uid", &place.uid.to_string()),
            ])
            .with("status", "Draft saved.")
            .into_response())
    }
}

/// The form as a message. The outer error is the form's, the inner one the mail server's.
async fn write(login: &Login, form: &Form, mail: &dyn MailStore) -> laravel::Result<Result<Letter, StoreError>> {
    let read = |typed: &Option<String>| compose::recipients(typed.as_deref().unwrap_or_default());
    let to = match read(&form.to) {
        Ok(people) => people,
        Err(error) => invalid!(to => format!("{error}.")),
    };
    let cc = match read(&form.cc) {
        Ok(people) => people,
        Err(error) => invalid!(cc => format!("{error}.")),
    };
    let bcc = match read(&form.bcc) {
        Ok(people) => people,
        Err(error) => invalid!(bcc => format!("{error}.")),
    };

    let mut thread = Thread::default();
    let mut files = Vec::new();
    if let Some(place) = form.source() {
        let raw = match mail.raw(login, &place.folder, place.uid).await {
            Ok(Some(raw)) => raw,
            Ok(None) => {
                invalid!(send => "The message this came from was moved or deleted. Copy your text into a new message.")
            }
            Err(error) => return Ok(Err(error)),
        };
        match form.start {
            Start::Reply | Start::ReplyAll => thread = Thread::answering(&raw),
            Start::Draft => thread = Thread::of(&raw),
            Start::New | Start::Forward => {}
        }
        files.extend(form.keep.iter().filter_map(|&index| message::file(&raw, index)));
    }
    for file in &form.files {
        files.push(File {
            name: message::safe_name(file.client_name()).unwrap_or_else(|| "attachment".to_owned()),
            content_type: file.content_type().unwrap_or("application/octet-stream").to_owned(),
            contents: file.bytes().await?,
        });
    }

    let name = Mailbox::query()
        .filter(Mailbox::address.eq(login.address.as_str()))
        .first()
        .await?
        .and_then(|mailbox| mailbox.display_name)
        .filter(|name| !name.is_empty());
    Ok(Ok(Letter {
        id: format!("{}@{}", laravel::str::random(32), login.address.domain()),
        at: laravel::now().timestamp(),
        from: Person {
            name,
            address: login.address.to_string(),
        },
        to,
        cc,
        bcc,
        subject: form.subject.clone().unwrap_or_default(),
        text: form.text.clone().unwrap_or_default(),
        thread,
        files,
    }))
}

fn check_size(message: &[u8], webmail: &Webmail) -> laravel::Result<()> {
    if message.len() > webmail.message_size_limit {
        let megabytes = webmail.max_file_bytes() / 1_000_000;
        invalid!(files => format!("Too big to send. Keep the files under {megabytes} MB in all."));
    }
    Ok(())
}

fn not_sent(error: &SubmitError) -> String {
    match error {
        SubmitError::TryLater(reply) if reply.contains("Ratelimit") => {
            "Not sent: this mailbox has reached its sending limit. Save it as a draft and try again in an hour."
                .to_owned()
        }
        SubmitError::Refused(reply) => format!("Not sent. The mail server refused it: {reply}"),
        SubmitError::TryLater(_) | SubmitError::Unreachable(_) | SubmitError::Message(_) => {
            "Not sent: the mail server isn't answering. Save it as a draft or try again in a minute.".to_owned()
        }
    }
}

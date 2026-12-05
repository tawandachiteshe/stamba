use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use laravel::config::Section;
use laravel::model::{create, update};
use laravel::queue::{Queueable, job};
use laravel::task;

use crate::addresses;
use crate::calendars::answers::{self, Answer};
use crate::calendars::ical::{self, Invite, Method};
use crate::calendars::invites::{self, Dropped, Outcome, Verdict};
use crate::calendars::sharing::RadicaleDir;
use crate::config::mailserver::{DashboardMailbox, MailServer};
use crate::maillog::rspamd;
use crate::mailserver::{Address, ConfigDir};
use crate::models::{AuditAction, AuditLog, InviteAnswer, InviteEvent, InviteResult, MailMessage, Mailbox};
use crate::submission::{self, Envelope};

/// The mail log is read every minute too; give it time to record Rspamd's verdict.
const WAIT_FOR_VERDICT_SECONDS: u64 = 15 * 60;
/// More than this in a minute is a flood; the rest wait for the next run.
const MAX_PER_RUN: usize = 200;
/// For each step of handing an answer to the mail server.
const SUBMIT_TIMEOUT: Duration = Duration::from_secs(15);

/// Puts the meeting invites DMS dropped into people's Personal calendars
/// (see [`crate::calendars::invites`]).
#[derive(Debug, Queueable)]
pub struct ReadInvites;

#[job(name = "calendars.read_invites", timeout = 2.minutes())]
impl ReadInvites {
    async fn handle(self, server: Section<MailServer>) -> laravel::Result<()> {
        let (Some(config), Some(radicale)) = (set(server.config_dir.as_ref()), set(server.radicale_dir.as_ref()))
        else {
            return Ok(());
        };
        let spool = ConfigDir::new(config).invites();
        let dir = RadicaleDir::new(radicale);
        for file in task::spawn_blocking(move || waiting(&spool)).await?? {
            if let Err(error) = handle_one(&file, &dir).await {
                // Left in the folder: the next run tries again.
                tracing::warn!(file = %file.path.display(), %error, "invite not processed");
            }
        }
        Ok(())
    }
}

fn set(value: Option<&String>) -> Option<String> {
    value.filter(|value| !value.is_empty()).cloned()
}

struct Spooled {
    path: PathBuf,
    bytes: Vec<u8>,
    age_seconds: u64,
}

/// Finished drops (the pipe script renames them into place), oldest first.
fn waiting(spool: &std::path::Path) -> std::io::Result<Vec<Spooled>> {
    let entries = match std::fs::read_dir(spool) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut names: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "eml")
                && !path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with('.'))
        })
        .collect();
    // Named `<nanoseconds>-<random>.eml`, so names sort by arrival.
    names.sort();
    names.truncate(MAX_PER_RUN);
    let now = SystemTime::now();
    names
        .into_iter()
        .map(|path| {
            let modified = std::fs::metadata(&path)?.modified()?;
            Ok(Spooled {
                bytes: std::fs::read(&path)?,
                age_seconds: now.duration_since(modified).map_or(0, |age| age.as_secs()),
                path,
            })
        })
        .collect()
}

/// What to record for one drop, before the row is written.
struct Record {
    mailbox: Option<Mailbox>,
    recipient: String,
    dropped: Option<Dropped>,
    invite: Option<Invite>,
}

async fn handle_one(file: &Spooled, dir: &RadicaleDir) -> laravel::Result<()> {
    let dropped = match Dropped::read(&file.bytes) {
        Ok(dropped) => dropped,
        Err(error) => {
            tracing::warn!(file = %file.path.display(), %error, "unreadable invite drop");
            return remove(file).await;
        }
    };
    let mailbox = Mailbox::query()
        .filter(Mailbox::address.eq(dropped.recipient.as_str()))
        .first()
        .await?;
    let mut record = Record {
        mailbox,
        recipient: dropped.recipient.to_string(),
        dropped: Some(dropped.clone()),
        invite: None,
    };

    let Some(text) = dropped.calendar.as_deref() else {
        return finish(
            file,
            record,
            Outcome::NotAdded("No calendar data in the message".into()),
        )
        .await;
    };
    let invite = match Invite::parse(text) {
        Ok(invite) => invite,
        Err(error) => {
            let outcome = Outcome::NotAdded(format!("Couldn't read the invitation: {error}"));
            return finish(file, record, outcome).await;
        }
    };
    // Replies and the like come and go all day; they are not invites to log.
    if matches!(invite.method, Method::Other(_)) {
        return remove(file).await;
    }
    record.invite = Some(invite.clone());
    if record.mailbox.is_none() {
        return finish(file, record, Outcome::Ignored("Not a mailbox here".into())).await;
    }

    let Some(verdict) = verdict(dropped.queue_id.as_deref()).await? else {
        if file.age_seconds < WAIT_FOR_VERDICT_SECONDS {
            return Ok(());
        }
        let outcome = Outcome::NotAdded("The mail log has no spam or DKIM result for it".into());
        return finish(file, record, outcome).await;
    };
    let own = own_addresses(&dropped.recipient).await?;
    let outcome = if let Err(refused) = invites::screen(&invite, verdict, &own) {
        refused
    } else {
        let (dir, address, from) = (dir.clone(), dropped.recipient.clone(), dropped.from.clone());
        let applied = invite.clone();
        task::spawn_blocking(move || invites::apply(&dir, &address, &applied, from.as_deref())).await??
    };
    if let Some(mailbox) = &record.mailbox {
        follow(mailbox, &invite, &own, &outcome).await?;
    }
    finish(file, record, outcome).await
}

/// Starts or stops following the event for the person's answer (see [`SendAnswers`]).
async fn follow(mailbox: &Mailbox, invite: &Invite, own: &[String], outcome: &Outcome) -> laravel::Result<()> {
    let followed = InviteAnswer::query()
        .filter(InviteAnswer::mailbox_id.eq(mailbox.id))
        .filter(InviteAnswer::uid.eq(invite.uid.as_str()))
        .first()
        .await?;
    match outcome {
        Outcome::Added | Outcome::Updated => {
            let (Some((attendee, partstat)), Some(organizer)) =
                (ical::answer_of(&invite.stored(), own), invite.organizer.clone())
            else {
                return Ok(());
            };
            let partstat = partstat.as_str().to_owned();
            if let Some(mut row) = followed {
                update!(row {
                    attendee,
                    organizer,
                    summary: invite.summary.clone(),
                    starts: invite.starts.clone(),
                    partstat,
                })
                .await?;
            } else if invite.uid.len() <= 255 {
                create!(InviteAnswer {
                    mailbox_id: mailbox.id,
                    uid: invite.uid.as_str(),
                    attendee,
                    organizer,
                    summary: invite.summary.clone(),
                    starts: invite.starts.clone(),
                    partstat,
                })
                .await?;
            }
        }
        Outcome::Cancelled => {
            if let Some(row) = followed {
                row.delete().await?;
            }
        }
        Outcome::NotAdded(_) | Outcome::Ignored(_) => {}
    }
    Ok(())
}

/// Rspamd's verdict as the mail log recorded it; `None` until both halves are in.
async fn verdict(queue_id: Option<&str>) -> laravel::Result<Option<Verdict>> {
    let Some(queue_id) = queue_id else {
        return Ok(None);
    };
    let message = MailMessage::query()
        .filter(MailMessage::queue_id.eq(Some(queue_id.to_owned())))
        .first()
        .await?;
    Ok(message.and_then(|message| {
        Some(Verdict {
            spam: rspamd::is_spam(message.spam_verdict.as_deref()?),
            authenticated: message.sasl_username.is_some()
                || rspamd::dkim_passed(message.checks.as_deref().unwrap_or_default()),
        })
    }))
}

/// The mailbox and every alias (or catch-all, as `@domain`) that delivers to it.
async fn own_addresses(mailbox: &Address) -> laravel::Result<Vec<String>> {
    let mut own = vec![mailbox.to_string()];
    for (alias, _) in addresses::aliases_forwarding_to(mailbox.as_str()).await? {
        own.push(alias.address);
    }
    Ok(own)
}

async fn finish(file: &Spooled, record: Record, outcome: Outcome) -> laravel::Result<()> {
    let (result, note) = match outcome {
        Outcome::Added => (InviteResult::Added, None),
        Outcome::Updated => (InviteResult::Updated, None),
        Outcome::Cancelled => (InviteResult::Cancelled, None),
        Outcome::NotAdded(why) => (InviteResult::NotAdded, Some(why)),
        Outcome::Ignored(why) => (InviteResult::Ignored, Some(why)),
    };
    let invite = record.invite.as_ref();
    let dropped = record.dropped.as_ref();
    let event = create!(InviteEvent {
        mailbox_id: record.mailbox.as_ref().map(|mailbox| mailbox.id),
        recipient: record.recipient.as_str(),
        sender: dropped.and_then(|d| d.from.clone()),
        organizer: invite.and_then(|i| i.organizer.clone()),
        uid: invite.map(|i| i.uid.chars().take(255).collect::<String>()),
        method: invite.map(|i| i.method.to_string()),
        summary: invite
            .and_then(|i| i.summary.clone())
            .or_else(|| dropped.and_then(|d| d.subject.clone()))
            .map(|s| s.chars().take(500).collect::<String>()),
        starts: invite
            .and_then(|i| i.starts.clone())
            .map(|s| s.chars().take(80).collect::<String>()),
        result,
        note: note.map(|n| n.chars().take(255).collect::<String>()),
        queue_id: dropped.and_then(|d| d.queue_id.clone()),
    })
    .await?;
    if result == InviteResult::Added
        && let Some(mailbox) = &record.mailbox
    {
        let subject = format!(
            "{} from {} added to {}'s calendar",
            event.summary.as_deref().unwrap_or("An invite"),
            event
                .organizer
                .as_deref()
                .or(event.sender.as_deref())
                .unwrap_or("someone"),
            mailbox.address
        );
        AuditLog::record_automatic(AuditAction::InviteAddedToCalendar, &subject, Some(mailbox.domain_id)).await?;
    }
    remove(file).await
}

async fn remove(file: &Spooled) -> laravel::Result<()> {
    let path = file.path.clone();
    task::spawn_blocking(move || std::fs::remove_file(path)).await??;
    Ok(())
}

/// Sends the organiser each new answer people give in their calendar apps (see
/// [`crate::calendars::answers`]). Without the dashboard's own mailbox it sends nothing, and
/// answers wait.
#[derive(Debug, Queueable)]
pub struct SendAnswers;

#[job(name = "calendars.send_answers", timeout = 2.minutes())]
impl SendAnswers {
    async fn handle(self, server: Section<MailServer>, dashboard: Section<DashboardMailbox>) -> laravel::Result<()> {
        let (Some((login, password)), Some(radicale)) = (dashboard.credentials(), set(server.radicale_dir.as_ref()))
        else {
            return Ok(());
        };
        let dir = RadicaleDir::new(radicale);
        let mut by_mailbox: BTreeMap<u64, Vec<InviteAnswer>> = BTreeMap::new();
        for row in InviteAnswer::query().get().await? {
            by_mailbox.entry(row.mailbox_id).or_default().push(row);
        }
        let sender = Sender {
            server: server.submission(SUBMIT_TIMEOUT),
            login,
            password,
        };
        for (mailbox_id, rows) in by_mailbox {
            let Some(mailbox) = Mailbox::find(mailbox_id).await? else {
                continue;
            };
            let Ok(address) = mailbox.address.parse::<Address>() else {
                continue;
            };
            let uids: Vec<String> = rows.iter().map(|row| row.uid.clone()).collect();
            let (dir, at) = (dir.clone(), address.clone());
            let events = task::spawn_blocking(move || answers::events(&dir, &at, &uids)).await??;
            for row in rows {
                match events.get(&row.uid) {
                    Some(stored) => sender.answer(&mailbox, row, stored).await?,
                    // Deleted in an app: no answer to send, and nothing left to follow.
                    None => row.delete().await?,
                }
            }
        }
        Ok(())
    }
}

struct Sender<'a> {
    server: submission::Server,
    login: &'a str,
    password: &'a str,
}

impl Sender<'_> {
    async fn answer(&self, mailbox: &Mailbox, mut row: InviteAnswer, stored: &str) -> laravel::Result<()> {
        let Some((_, partstat)) = ical::answer_of(stored, std::slice::from_ref(&row.attendee)) else {
            return Ok(());
        };
        if partstat.as_str() == row.partstat {
            return Ok(());
        }
        let stamp = laravel::now().timestamp().strftime("%Y%m%dT%H%M%SZ").to_string();
        let answer = if partstat.is_answer() {
            Answer::from_event(stored, &row.attendee, partstat.clone(), &row.organizer, &stamp)
        } else {
            None
        };
        let Some(answer) = answer else {
            // Back to "no answer", or one we don't send: just remember it.
            update!(row {
                partstat: partstat.as_str().to_owned()
            })
            .await?;
            return Ok(());
        };

        let body = answer.to_bytes(answers::domain_of(&row.attendee))?;
        let envelope = Envelope {
            from: self.login,
            to: vec![row.organizer.as_str()],
        };
        let sent = submission::submit_raw(&self.server, self.login, self.password, &envelope, &body).await;
        let (result, note, queue_id) = match sent {
            Ok(accepted) => (InviteResult::Answered, partstat.label().to_owned(), accepted.queue_id),
            Err(error) if !error.is_permanent() => {
                tracing::warn!(uid = %row.uid, %error, "answer not sent yet");
                return Ok(());
            }
            Err(error) => (InviteResult::AnswerFailed, error.reply().to_owned(), None),
        };
        create!(InviteEvent {
            mailbox_id: Some(mailbox.id),
            recipient: mailbox.address.as_str(),
            sender: Some(row.attendee.clone()),
            organizer: Some(row.organizer.clone()),
            uid: Some(row.uid.clone()),
            method: Some("REPLY"),
            summary: row.summary.clone(),
            starts: row.starts.clone(),
            result,
            note: Some(note.chars().take(255).collect::<String>()),
            queue_id,
        })
        .await?;
        // A refused answer isn't tried again: the person can answer again, or reply by email.
        update!(row {
            partstat: partstat.as_str().to_owned(),
            answered_at: Some(laravel::now().timestamp()),
        })
        .await?;
        Ok(())
    }
}

//! Turns parsed log events into `mail_messages`, `mail_deliveries` and `failed_logins` rows, and
//! records sign-ins on mailboxes. Run inside one transaction with the cursor update, so a crash
//! never stores a line twice.

use laravel::model::{create, update};
use laravel::time::{SignedDuration, Timestamp};

use crate::maillog::dovecot::{self, Login};
use crate::maillog::postfix::{AttemptStatus, Event};
use crate::maillog::rspamd::Scan;
use crate::models::{DeliveryStatus, Direction, FailedLogin, MailDelivery, MailMessage, Mailbox};

/// Postfix reuses short queue IDs eventually; a message is matched to lines from at most this
/// long after it arrived (its 5-day queue lifetime plus a day).
const QUEUE_ID_WINDOW_HOURS: i64 = 6 * 24;
const SUBJECT_MAX_CHARS: usize = 500;

/// Applies one `mail.log` line.
pub async fn mail_line(line: &str) -> laravel::Result<()> {
    if let Some(event) = crate::maillog::postfix::event(line) {
        return postfix(event).await;
    }
    if let Some(login) = dovecot::login(line) {
        return signed_in(login).await;
    }
    if let Some(failed) = dovecot::failed_login(line) {
        create!(FailedLogin {
            at: failed.at,
            address: failed.address,
            protocol: failed.protocol.as_str(),
            ip: failed.ip.map(|ip| ip.to_string()),
            attempts: i32::try_from(failed.attempts).unwrap_or(i32::MAX),
        })
        .await?;
    }
    Ok(())
}

/// Applies one `rspamd.log` line: the spam verdict and authentication results of a message.
pub async fn rspamd_line(line: &str) -> laravel::Result<()> {
    let Some(scan) = crate::maillog::rspamd::scan(line) else {
        return Ok(());
    };
    // Rspamd logs its verdict moments after Postfix hands it the message, so the newest
    // message with this queue ID is the one.
    let newest = MailMessage::query()
        .filter(MailMessage::queue_id.eq(scan.queue_id.as_str()))
        .order_by(MailMessage::id.desc())
        .first()
        .await?;
    if let Some(mut message) = newest {
        let checks = Some(scan.checks()).filter(|checks| !checks.is_empty());
        update!(message {
            spam_verdict: Some(Scan::verdict(&scan)),
            checks
        })
        .await?;
    }
    Ok(())
}

async fn postfix(event: Event) -> laravel::Result<()> {
    match event {
        Event::Started {
            queue_id,
            at,
            client,
            sasl_username,
        } => {
            if latest(&queue_id, &at).await?.is_some() {
                return Ok(());
            }
            // Signed in, or handed in on the server itself (pickup): it is going out.
            let direction = if sasl_username.is_some() || client.is_none() {
                Direction::Outgoing
            } else {
                Direction::Incoming
            };
            create!(MailMessage {
                queue_id: Some(queue_id),
                received_at: at,
                direction,
                client,
                sasl_username
            })
            .await?;
        }
        Event::Subject { queue_id, at, subject } => {
            let mut message = message_for(&queue_id, &at).await?;
            let subject: String = subject.chars().take(SUBJECT_MAX_CHARS).collect();
            update!(message { subject: Some(subject) }).await?;
        }
        Event::Queued {
            queue_id,
            at,
            sender,
            size,
        } => {
            let mut message = message_for(&queue_id, &at).await?;
            let size = i64::try_from(size).ok();
            update!(message {
                sender: Some(sender).filter(|s| !s.is_empty()),
                size
            })
            .await?;
        }
        Event::Attempt {
            queue_id,
            at,
            recipient,
            relay,
            status,
            reply,
        } => {
            let message = message_for(&queue_id, &at).await?;
            let status = match status {
                AttemptStatus::Sent => DeliveryStatus::Sent,
                AttemptStatus::Deferred => DeliveryStatus::Deferred,
                AttemptStatus::Bounced => DeliveryStatus::Bounced,
                AttemptStatus::Expired => DeliveryStatus::Expired,
            };
            deliver(&message, &recipient, status, Some(relay), reply, at).await?;
        }
        Event::MilterRejected {
            queue_id,
            at,
            reply,
            sender,
            recipient,
        } => {
            let mut message = message_for(&queue_id, &at).await?;
            if message.sender.is_none() && !sender.is_empty() {
                update!(message { sender: Some(sender) }).await?;
            }
            deliver(&message, &recipient, DeliveryStatus::Rejected, None, reply, at).await?;
        }
        Event::Refused {
            at,
            client,
            reply,
            sender,
            recipient,
        } => {
            let message = create!(MailMessage {
                received_at: at,
                direction: Direction::Incoming,
                sender: Some(sender).filter(|s| !s.is_empty()),
                client: Some(client),
            })
            .await?;
            deliver(&message, &recipient, DeliveryStatus::Rejected, None, reply, at).await?;
        }
    }
    Ok(())
}

/// The newest message with this queue ID received within the window before `at`.
async fn latest(queue_id: &str, at: &Timestamp) -> laravel::Result<Option<MailMessage>> {
    let since = at
        .checked_sub(SignedDuration::from_hours(QUEUE_ID_WINDOW_HOURS))
        .unwrap_or(*at);
    MailMessage::query()
        .filter(MailMessage::queue_id.eq(queue_id))
        .filter(MailMessage::received_at.ge(since))
        .order_by(MailMessage::id.desc())
        .first()
        .await
}

/// The message for a queue ID, created when its first lines were before the cursor started
/// (or it was made by Postfix itself, like a bounce notice).
async fn message_for(queue_id: &str, at: &Timestamp) -> laravel::Result<MailMessage> {
    if let Some(message) = latest(queue_id, at).await? {
        return Ok(message);
    }
    create!(MailMessage {
        queue_id: Some(queue_id),
        received_at: *at,
        direction: Direction::Outgoing
    })
    .await
}

async fn deliver(
    message: &MailMessage,
    recipient: &str,
    status: DeliveryStatus,
    relay: Option<String>,
    reply: String,
    at: Timestamp,
) -> laravel::Result<()> {
    let existing = MailDelivery::query()
        .filter(MailDelivery::mail_message_id.eq(message.id))
        .filter(MailDelivery::recipient.eq(recipient))
        .first()
        .await?;
    match existing {
        Some(mut delivery) => {
            let attempts = delivery.attempts.saturating_add(1);
            update!(delivery {
                status,
                relay,
                reply: Some(reply),
                attempts,
                attempted_at: at
            })
            .await?;
        }
        None => {
            create!(MailDelivery {
                mail_message_id: message.id,
                recipient,
                status,
                relay,
                reply: Some(reply),
                attempts: 1,
                attempted_at: at,
            })
            .await?;
        }
    }
    Ok(())
}

async fn signed_in(login: Login) -> laravel::Result<()> {
    let Some(mut mailbox) = Mailbox::query()
        .filter(Mailbox::address.eq(login.address.as_str()))
        .first()
        .await?
    else {
        return Ok(());
    };
    if mailbox.last_login_at.is_some_and(|seen| seen >= login.at) {
        return Ok(());
    }
    let client = match login.ip {
        Some(ip) => format!("{} from {ip}", login.protocol.as_str()),
        None => login.protocol.as_str().to_owned(),
    };
    update!(mailbox {
        last_login_at: Some(login.at),
        last_client: Some(client)
    })
    .await?;
    Ok(())
}

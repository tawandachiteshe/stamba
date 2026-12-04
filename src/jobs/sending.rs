use laravel::config::Section;
use laravel::model::update;
use laravel::queue::{Queueable, job};

use crate::config::mailserver::MailServer;
use crate::models::{SendEvent, SendStatus, Sender};
use crate::submission::{self, Outgoing, Server};

/// How much of a reply to keep on the send's row (the column's length).
const REPLY_CHARS: usize = 500;

#[derive(Debug, thiserror::Error)]
enum CantSend {
    #[error("the sender was revoked before the email went out")]
    Revoked,
    #[error("the sender has no stored SMTP password; rotate its keys")]
    NoPassword,
}

/// Submits one email accepted by the API, signed in as its sender. Retries while the mail
/// server says "try later" (for example the sender's hourly limit in Rspamd); a 5xx is final.
#[derive(Debug, Queueable)]
pub struct SubmitEmail {
    pub send_event_id: u64,
    pub email: Outgoing,
}

#[job(name = "sending.submit", tries = 6, backoff = [1.minutes(), 5.minutes(), 15.minutes(), 30.minutes(), 1.hours()], timeout = 2.minutes())]
impl SubmitEmail {
    async fn handle(self, server: Section<MailServer>) -> laravel::Result<()> {
        let mut event = SendEvent::query().find_or_fail(self.send_event_id).await?;
        let sender = Sender::query().find_or_fail(event.sender_id).await?;
        let attempts = event.attempts.saturating_add(1);
        let password = match (&sender.revoked_at, &sender.smtp_password) {
            (Some(_), _) => return give_up(event, attempts, &CantSend::Revoked.to_string()).await,
            (None, None) => return give_up(event, attempts, &CantSend::NoPassword.to_string()).await,
            (None, Some(password)) => password.clone(),
        };
        let target = Server {
            host: server
                .submission_host
                .clone()
                .filter(|host| !host.is_empty())
                .unwrap_or_else(|| server.hostname.clone()),
            port: server.submission_port,
            tls: server.submission_tls,
            allow_invalid_certs: server.submission_allow_invalid_certs,
        };

        match submission::submit(&target, &sender.login, &password, &self.email).await {
            Ok(accepted) => {
                update!(event {
                    status: SendStatus::Submitted,
                    queue_id: accepted.queue_id,
                    reply: Some(clip(&accepted.reply)),
                    attempts: attempts,
                    submitted_at: Some(laravel::now().timestamp())
                })
                .await?;
                Ok(())
            }
            Err(error) if error.is_permanent() => give_up(event, attempts, error.reply()).await,
            Err(error) => {
                update!(event {
                    status: SendStatus::Retrying,
                    reply: Some(clip(error.reply())),
                    attempts: attempts
                })
                .await?;
                // Returning the error makes the worker try again after the next backoff.
                Err(error.into())
            }
        }
    }

    async fn failed(self, error: &laravel::Error) -> laravel::Result<()> {
        tracing::warn!(send_event_id = self.send_event_id, %error, "API email gave up");
        let mut event = SendEvent::query().find_or_fail(self.send_event_id).await?;
        update!(event {
            status: SendStatus::Failed
        })
        .await?;
        Ok(())
    }
}

async fn give_up(mut event: SendEvent, attempts: i32, reply: &str) -> laravel::Result<()> {
    update!(event {
        status: SendStatus::Failed,
        reply: Some(clip(reply)),
        attempts: attempts
    })
    .await?;
    Ok(())
}

fn clip(reply: &str) -> String {
    reply.chars().take(REPLY_CHARS).collect()
}

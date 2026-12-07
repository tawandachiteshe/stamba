use std::path::PathBuf;

use laravel::config::Section;
use laravel::model::{create, update};
use laravel::queue::{Queueable, job};
use laravel::task;

use crate::config::mailserver::MailServer;
use crate::mailserver::ConfigDir;
use crate::mailserver::apply::{MailLog, SystemClock};
use crate::mailserver::dkim::PrivateKeyPem;
use crate::mailserver::ops::{self, MailOp};
use crate::mailserver::senders::{self, SenderRule};
use crate::models::{DkimKey, Domain, JobRun, JobRunStatus, Sender, User};

#[derive(Debug, thiserror::Error)]
#[error("{0} is not set, so the dashboard cannot reach the mail server's files")]
struct NotConfigured(&'static str);

/// Applies one [`MailOp`] and records how it went on its [`JobRun`]. Runs on the `mailserver`
/// queue, drained by one worker with `--concurrency=1`, so two changes never edit a file at once.
#[derive(Queueable)]
pub struct MailServerJob {
    pub run: JobRun,
    pub op: MailOp,
}

impl MailServerJob {
    /// Records the run as queued and dispatches it.
    pub async fn start(op: MailOp, actor: &User) -> laravel::Result<JobRun> {
        Self::start_as(op, Some(actor.id)).await
    }

    /// For changes the scheduler makes on its own, such as finishing a DKIM key change.
    pub async fn start_scheduled(op: MailOp) -> laravel::Result<JobRun> {
        Self::start_as(op, None).await
    }

    async fn start_as(op: MailOp, actor_id: Option<u64>) -> laravel::Result<JobRun> {
        let run = create!(JobRun {
            operation: op.name(),
            subject: op.subject(),
            actor_id,
        })
        .await?;

        Self { run: run.clone(), op }.dispatch().await?;

        Ok(run)
    }
}

#[job(name = "mailserver.apply", queue = "mailserver", timeout = 2.minutes())]
impl MailServerJob {
    async fn handle(self, server: Section<MailServer>) -> laravel::Result<()> {
        let Self { mut run, op } = self;
        update!(run {
            status: JobRunStatus::Applying
        })
        .await?;

        match apply(op, &server).await {
            Ok(()) => {
                update!(run {
                    status: JobRunStatus::Done,
                    message: None::<String>
                })
                .await?;
                Ok(())
            }
            Err(error) => {
                tracing::warn!(run_id = run.id, operation = %run.operation, %error, "mail server change failed");
                update!(run {
                    status: JobRunStatus::Failed,
                    message: Some(error.to_string())
                })
                .await?;
                Err(error)
            }
        }
    }
}

async fn apply(op: MailOp, server: &MailServer) -> laravel::Result<()> {
    let op = with_sender_rules(with_private_key(op).await?).await?;
    let config_dir = set(server.config_dir.as_ref()).ok_or(NotConfigured("MAILSERVER_CONFIG_DIR"))?;
    let log_dir = set(server.log_dir.as_ref()).ok_or(NotConfigured("MAIL_LOG_DIR"))?;
    let timeout = *server.apply_timeout;

    task::spawn_blocking(move || {
        // Note where the log ends before writing, so only reloads caused by this change count.
        let mut log = MailLog::from_end(PathBuf::from(log_dir).join("mail.log"))?;
        ops::run(&op, &ConfigDir::new(config_dir), &mut log, &SystemClock, timeout)
    })
    .await??;

    Ok(())
}

/// Puts the mailbox sending limits in place when the mail server lacks them: after the first
/// deploy, or one that changes them. Scheduled hourly.
#[derive(Debug, Default, Queueable)]
pub struct EnsureSendingLimits;

#[job(name = "mailserver.ensure_limits", timeout = 1.minutes())]
impl EnsureSendingLimits {
    async fn handle(self, server: Section<MailServer>) -> laravel::Result<()> {
        let Some(dir) = set(server.config_dir.as_ref()) else {
            return Ok(());
        };
        if !task::spawn_blocking(move || senders::mailbox_limits_set(&ConfigDir::new(dir))).await?? {
            MailServerJob::start_scheduled(MailOp::SyncSenders { rules: None }).await?;
        }
        Ok(())
    }
}

/// An empty variable counts as unset; tests blank these so a developer's `.env` never leaks in.
fn set(value: Option<&String>) -> Option<String> {
    value.filter(|value| !value.is_empty()).cloned()
}

/// The one secret a queued op needs, loaded here so it never sits in the queue.
async fn with_private_key(op: MailOp) -> laravel::Result<MailOp> {
    let MailOp::PutDkimKey {
        domain,
        selector,
        activate,
        private_key: None,
    } = op
    else {
        return Ok(op);
    };
    let owner = Domain::query()
        .filter(Domain::name.eq(domain.as_str()))
        .first_or_fail()
        .await?;
    let key = DkimKey::query()
        .filter(DkimKey::domain_id.eq(owner.id))
        .filter(DkimKey::selector.eq(selector.as_str()))
        .first_or_fail()
        .await?;

    Ok(MailOp::PutDkimKey {
        domain,
        selector,
        activate,
        private_key: Some(PrivateKeyPem::new(key.private_key.to_string())),
    })
}

/// Every active sender's From addresses and limits, read now so the files match the database.
async fn with_sender_rules(op: MailOp) -> laravel::Result<MailOp> {
    let MailOp::SyncSenders { rules: None } = op else {
        return Ok(op);
    };
    let senders = Sender::query()
        .with(Sender::from_addresses)
        .filter(Sender::revoked_at.is_null())
        .order_by(Sender::login.asc())
        .get()
        .await?;
    let mut rules = Vec::with_capacity(senders.len());
    for sender in senders {
        rules.push(SenderRule {
            login: sender.login.parse()?,
            from: sender
                .froms()
                .iter()
                .map(|from| from.parse())
                .collect::<Result<_, _>>()?,
            per_hour: u32::try_from(sender.limit_hour).unwrap_or(0),
            per_day: u32::try_from(sender.limit_day).unwrap_or(0),
        });
    }
    Ok(MailOp::SyncSenders { rules: Some(rules) })
}

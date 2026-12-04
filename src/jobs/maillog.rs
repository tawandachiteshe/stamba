use std::path::{Path, PathBuf};

use laravel::config::Section;
use laravel::db;
use laravel::queue::{Queueable, job};
use laravel::task;
use laravel::time::SignedDuration;

use crate::config::mailserver::MailServer;
use crate::maillog::{store, tail};
use crate::models::{FailedLogin, LogCursor, MailMessage};

const MAIL_LOG: &str = "mail.log";
const RSPAMD_LOG: &str = "rspamd.log";
/// The Logs page promises 30 days (Logs.dc.html).
const KEEP_DAYS: i64 = 30;

/// Reads what DMS logged since the last run into the Logs tables, and records sign-ins.
#[derive(Debug, Queueable)]
pub struct ReadMailLog;

#[job(name = "maillog.read", timeout = 5.minutes())]
impl ReadMailLog {
    async fn handle(self, server: Section<MailServer>) -> laravel::Result<()> {
        // Without the logs mounted there is nothing to read; not an error on every run.
        let Some(dir) = server.log_dir.clone().filter(|dir| !dir.is_empty()) else {
            return Ok(());
        };
        let dir = PathBuf::from(dir);
        // mail.log first: it creates the messages Rspamd's verdicts are attached to.
        read(&dir, MAIL_LOG).await?;
        read(&dir, RSPAMD_LOG).await
    }
}

async fn read(dir: &Path, name: &'static str) -> laravel::Result<()> {
    let cursor = LogCursor::position(name).await?;
    let path = dir.join(name);
    let (text, next) = task::spawn_blocking(move || tail::read_new(&path, cursor)).await??;

    db::transaction(async |_tx| {
        for line in text.lines() {
            if name == MAIL_LOG {
                store::mail_line(line).await?;
            } else {
                store::rspamd_line(line).await?;
            }
        }
        if let Some(next) = next {
            LogCursor::save(name, next).await?;
        }
        Ok(())
    })
    .await
}

/// Deletes log rows older than the 30 days the Logs page keeps.
#[derive(Debug, Queueable)]
pub struct PruneMailLog;

#[job(name = "maillog.prune", timeout = 10.minutes())]
impl PruneMailLog {
    async fn handle(self) -> laravel::Result<()> {
        let now = laravel::now().timestamp();
        let cutoff = now
            .checked_sub(SignedDuration::from_hours(KEEP_DAYS * 24))
            .unwrap_or(now);
        MailMessage::query()
            .filter(MailMessage::received_at.lt(cutoff))
            .delete()
            .await?;
        FailedLogin::query().filter(FailedLogin::at.lt(cutoff)).delete().await?;
        Ok(())
    }
}

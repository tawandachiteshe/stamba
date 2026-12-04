use std::collections::HashMap;
use std::path::PathBuf;

use laravel::config::Section;
use laravel::model::update;
use laravel::queue::{Queueable, job};
use laravel::task;

use crate::config::mailserver::MailServer;
use crate::maillog::dovecot::{self, Login};
use crate::maillog::tail;
use crate::models::{LogCursor, Mailbox};

const MAIL_LOG: &str = "mail.log";

/// Reads what DMS logged since the last run and records each mailbox's latest sign-in.
#[derive(Debug, Queueable)]
pub struct ReadMailLog;

#[job(name = "maillog.read", timeout = 5.minutes())]
impl ReadMailLog {
    async fn handle(self, server: Section<MailServer>) -> laravel::Result<()> {
        // Without the log mounted there is nothing to read; not an error on every run.
        let Some(dir) = server.log_dir.clone().filter(|dir| !dir.is_empty()) else {
            return Ok(());
        };
        let cursor = LogCursor::position(MAIL_LOG).await?;
        let path = PathBuf::from(dir).join(MAIL_LOG);
        let (text, next) = task::spawn_blocking(move || tail::read_new(&path, cursor)).await??;

        for login in latest_per_address(text.lines().filter_map(dovecot::login)).into_values() {
            record(login).await?;
        }
        if let Some(next) = next {
            LogCursor::save(MAIL_LOG, next).await?;
        }
        Ok(())
    }
}

fn latest_per_address(logins: impl Iterator<Item = Login>) -> HashMap<String, Login> {
    let mut latest: HashMap<String, Login> = HashMap::new();
    for login in logins {
        if latest.get(&login.address).is_none_or(|seen| seen.at < login.at) {
            latest.insert(login.address.clone(), login);
        }
    }
    latest
}

async fn record(login: Login) -> laravel::Result<()> {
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

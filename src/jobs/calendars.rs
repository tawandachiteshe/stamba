use laravel::config::Section;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::queue::{Queueable, job};

use crate::calendars::{self, Collection, SealedPassword};
use crate::config::mailserver::MailServer;
use crate::mailserver::Address;
use crate::models::{JobRun, JobRunStatus, User};

/// The operation name on the mailbox's job run, so its row says "Setting up" until it's done.
pub const OPERATION: &str = "set_up_calendars";
/// DMS loads a new account 2-7 s after the write; start after that.
const FIRST_TRY_AFTER_SECONDS: i64 = 15;

#[derive(Debug, thiserror::Error)]
#[error("RADICALE_URL is not set, so calendars and address books can't be created")]
struct NotConfigured;

/// Creates a new mailbox's `Personal` calendar and `Contacts` address book, signed in as the
/// mailbox. Retries while Dovecot doesn't know the login yet.
#[derive(Debug, Queueable)]
pub struct SetUpCalendars {
    pub run: JobRun,
    pub address: Address,
    pub password: SealedPassword,
}

impl SetUpCalendars {
    pub async fn start(address: Address, password: SealedPassword, actor: &User) -> laravel::Result<JobRun> {
        let run = create!(JobRun {
            operation: OPERATION,
            subject: address.as_str(),
            actor_id: Some(actor.id),
        })
        .await?;
        Self {
            run: run.clone(),
            address,
            password,
        }
        .dispatch()
        .delay(FIRST_TRY_AFTER_SECONDS.seconds())
        .await?;
        Ok(run)
    }
}

#[job(name = "calendars.set_up", tries = 6, backoff = [15.seconds(), 30.seconds(), 1.minutes(), 2.minutes(), 5.minutes()], timeout = 1.minutes())]
impl SetUpCalendars {
    async fn handle(self, server: Section<MailServer>) -> laravel::Result<()> {
        let Self {
            mut run,
            address,
            password,
        } = self;
        update!(run {
            status: JobRunStatus::Applying
        })
        .await?;
        let base = server
            .radicale_url
            .as_deref()
            .filter(|url| !url.is_empty())
            .ok_or(NotConfigured)?;
        let password = password.open()?;
        for collection in Collection::ALL {
            calendars::make(base, &address, &password, collection).await?;
        }
        update!(run {
            status: JobRunStatus::Done,
            message: None::<String>
        })
        .await?;
        Ok(())
    }

    async fn failed(self, error: &laravel::Error) -> laravel::Result<()> {
        let mut run = self.run;
        tracing::warn!(run_id = run.id, %error, "calendar setup failed");
        update!(run {
            status: JobRunStatus::Failed,
            message: Some(format!("Calendar not created: {error}"))
        })
        .await?;
        Ok(())
    }
}

use laravel::config::Section;
use laravel::model::{create, update};
use laravel::prelude::*;
use std::collections::HashMap;

use laravel::queue::{Queueable, job};
use laravel::task;

use crate::calendars::deleted;
use crate::calendars::sharing::{self, Access, Member, RadicaleDir, Shared};
use crate::calendars::{self, Collection, SealedPassword};
use crate::config::mailserver::MailServer;
use crate::mailserver::Address;
use crate::models::{JobRun, JobRunStatus, Mailbox, SharePermission, SharedCalendar, User};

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

/// The job-run subject for [`SyncCalendarSharing`], which rewrites every share at once.
pub const SHARING_SUBJECT: &str = "calendar-sharing";
const SHARING_OPERATION: &str = "sync_calendar_sharing";

#[derive(Debug, thiserror::Error)]
#[error("RADICALE_DIR is not set, so calendars can't be shared")]
struct NoRadicaleDir;

/// Makes Radicale's files match the shared calendars in the database (see
/// [`crate::calendars::sharing`]). On the `mailserver` queue, whose single worker means two
/// changes never write the rights file at once.
#[derive(Debug, Queueable)]
pub struct SyncCalendarSharing {
    pub run: JobRun,
}

impl SyncCalendarSharing {
    pub async fn start(actor: &User) -> laravel::Result<JobRun> {
        let run = create!(JobRun {
            operation: SHARING_OPERATION,
            subject: SHARING_SUBJECT,
            actor_id: Some(actor.id),
        })
        .await?;
        Self { run: run.clone() }.dispatch().await?;
        Ok(run)
    }
}

#[job(name = "calendars.sync_sharing", queue = "mailserver", timeout = 1.minutes())]
impl SyncCalendarSharing {
    async fn handle(self, server: Section<MailServer>) -> laravel::Result<()> {
        let mut run = self.run;
        update!(run {
            status: JobRunStatus::Applying
        })
        .await?;
        match sync_sharing(&server).await {
            Ok(()) => {
                update!(run {
                    status: JobRunStatus::Done,
                    message: None::<String>
                })
                .await?;
                Ok(())
            }
            Err(error) => {
                tracing::warn!(run_id = run.id, %error, "calendar sharing failed");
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

/// Writes Radicale's share links and rights file from the database.
pub async fn sync_sharing(server: &MailServer) -> laravel::Result<()> {
    let dir = server
        .radicale_dir
        .clone()
        .filter(|dir| !dir.is_empty())
        .ok_or(NoRadicaleDir)?;
    let calendars = shared_calendars().await?;
    task::spawn_blocking(move || sharing::write(&RadicaleDir::new(dir), &calendars)).await??;
    Ok(())
}

/// Every shared calendar with its owner and members, read now so the files match the database.
async fn shared_calendars() -> laravel::Result<Vec<Shared>> {
    let calendars = SharedCalendar::query()
        .with(SharedCalendar::shares)
        .order_by(SharedCalendar::id.asc())
        .get()
        .await?;
    let addresses: HashMap<u64, String> = Mailbox::query()
        .get()
        .await?
        .into_iter()
        .map(|mailbox| (mailbox.id, mailbox.address))
        .collect();
    let address = |id: u64| -> laravel::Result<Address> {
        let address = addresses
            .get(&id)
            .ok_or_else(|| laravel::Error::msg(format!("mailbox {id} is gone")))?;
        Ok(address.parse()?)
    };

    let mut rows = Vec::with_capacity(calendars.len());
    for calendar in calendars {
        let mut shares: Vec<_> = calendar.shares.iter().collect();
        shares.sort_by_key(|share| share.id);
        rows.push(Shared {
            id: calendar.id,
            owner: address(calendar.mailbox_id)?,
            path: calendar.path.parse()?,
            name: calendar.name.clone(),
            members: shares
                .into_iter()
                .map(|share| {
                    Ok(Member {
                        login: address(share.mailbox_id)?,
                        access: match share.permission {
                            SharePermission::View => Access::View,
                            SharePermission::Edit => Access::Edit,
                        },
                    })
                })
                .collect::<laravel::Result<_>>()?,
        });
    }
    Ok(rows)
}

/// Moves a deleted mailbox's calendars and address book out of Radicale's reach (see
/// [`crate::calendars::deleted`]). Its share links in other people's folders go with
/// [`SyncCalendarSharing`], which the deletion also starts.
#[derive(Debug, Queueable)]
pub struct RetireCalendars {
    pub address: Address,
}

#[job(name = "calendars.retire", tries = 3, backoff = [1.minutes(), 5.minutes()], timeout = 1.minutes())]
impl RetireCalendars {
    async fn handle(self, server: Section<MailServer>) -> laravel::Result<()> {
        let Some(dir) = radicale_dir(&server) else {
            return Ok(());
        };
        let (address, now) = (self.address, unix_now());
        task::spawn_blocking(move || deleted::retire(&dir, &address, now)).await??;
        Ok(())
    }
}

/// Deletes calendars of mailboxes deleted more than [`deleted::KEEP_DAYS`] ago.
#[derive(Debug, Queueable)]
pub struct PurgeDeletedCalendars;

#[job(name = "calendars.purge_deleted", timeout = 5.minutes())]
impl PurgeDeletedCalendars {
    async fn handle(self, server: Section<MailServer>) -> laravel::Result<()> {
        let Some(dir) = radicale_dir(&server) else {
            return Ok(());
        };
        let now = unix_now();
        let purged = task::spawn_blocking(move || deleted::purge(&dir, now)).await??;
        if purged > 0 {
            tracing::info!(purged, "deleted mailboxes' calendars purged");
        }
        Ok(())
    }
}

fn radicale_dir(server: &MailServer) -> Option<RadicaleDir> {
    server
        .radicale_dir
        .as_deref()
        .filter(|dir| !dir.is_empty())
        .map(RadicaleDir::new)
}

fn unix_now() -> u64 {
    u64::try_from(laravel::now().timestamp().as_second()).unwrap_or(0)
}

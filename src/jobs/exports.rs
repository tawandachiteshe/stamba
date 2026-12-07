use std::path::{Path, PathBuf};
use std::time::Duration;

use laravel::config::Section;
use laravel::model::update;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use laravel::task;
use laravel::time::Timestamp;
use tokio::sync::watch;

use crate::calendars::sharing::RadicaleDir;
use crate::config::mailserver::{DashboardMailbox, MailExports, MailServer};
use crate::exports::archive::{self, Built, ExportError, Format, Plan, Progress};
use crate::exports::maildir;
use crate::exports::notice::Notice;
use crate::mailserver::Address;
use crate::models::{ExportStatus, MailExport, User};
use crate::submission::{self, Envelope, SubmitError};

/// How long a finished file waits for its one download.
pub const KEEP_HOURS: i64 = 24;
/// For each step of handing the notice to the mail server.
const SUBMIT_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error("MAIL_DATA_DIR is not set, so there is no mail to read")]
    NoMailData,
    #[error("the dashboard's own mailbox (DASHBOARD_MAIL_LOGIN) is not set, so the mailbox owner can't be told")]
    NoDashboardMailbox,
    #[error("the mailbox owner couldn't be told, so nothing was exported: {0}")]
    Notice(SubmitError),
    #[error(transparent)]
    Archive(#[from] ExportError),
    #[error("{0}")]
    App(laravel::Error),
}

impl From<laravel::Error> for Failure {
    fn from(error: laravel::Error) -> Self {
        Self::App(error)
    }
}

/// Builds one export: tells the mailbox owner, then reads the Maildir and writes the file.
/// Runs once; a failed export is started again from the dialog.
#[derive(Debug, Queueable)]
pub struct BuildExport {
    pub export_id: u64,
}

#[job(name = "exports.build", timeout = 120.minutes())]
impl BuildExport {
    async fn handle(
        self,
        exports: Section<MailExports>,
        server: Section<MailServer>,
        dashboard: Section<DashboardMailbox>,
    ) -> laravel::Result<()> {
        let Some(mut export) = MailExport::query()
            .filter(MailExport::id.eq(self.export_id))
            .first()
            .await?
        else {
            return Ok(());
        };
        if export.status != ExportStatus::Queued {
            return Ok(());
        }
        update!(export {
            status: ExportStatus::Building,
            step: Some("Telling the mailbox owner".to_owned()),
        })
        .await?;
        if let Err(failure) = build(&mut export, &exports, &server, &dashboard).await {
            tracing::warn!(export_id = export.id, error = %failure, "mail export failed");
            update!(export {
                status: ExportStatus::Failed,
                error: Some(truncate(&failure.to_string(), 500)),
            })
            .await?;
        }
        Ok(())
    }

    async fn failed(self, error: &laravel::Error) -> laravel::Result<()> {
        tracing::warn!(export_id = self.export_id, %error, "mail export stopped");
        if let Some(mut export) = MailExport::query()
            .filter(MailExport::id.eq(self.export_id))
            .first()
            .await?
            && matches!(export.status, ExportStatus::Queued | ExportStatus::Building)
        {
            update!(export {
                status: ExportStatus::Failed,
                error: Some(truncate(&format!("The export stopped: {error}"), 500)),
            })
            .await?;
        }
        Ok(())
    }
}

async fn build(
    export: &mut MailExport,
    exports: &MailExports,
    server: &MailServer,
    dashboard: &DashboardMailbox,
) -> Result<(), Failure> {
    let address: Address = export.address.parse().map_err(laravel::Error::from)?;
    let mailbox_dir = exports.maildir(&address).ok_or(Failure::NoMailData)?;
    let (login, password) = dashboard.credentials().ok_or(Failure::NoDashboardMailbox)?;

    let notice = notice(export, login).await?;
    let body = notice.to_bytes().map_err(SubmitError::from).map_err(Failure::Notice)?;
    let envelope = Envelope {
        from: login,
        to: vec![address.as_str()],
    };
    submission::submit_raw(&server.submission(SUBMIT_TIMEOUT), login, password, &envelope, &body)
        .await
        .map_err(Failure::Notice)?;

    let format = Format::from(export.format);
    let today = laravel::now().format("%Y-%m-%d");
    let top = format!("{}_at_{}-{today}", address.local_part(), address.domain());
    let file_name = format!("{top}-{}.{}", export.id, format.extension());
    let dav = (export.calendars || export.contacts)
        .then(|| {
            server
                .radicale_dir
                .as_deref()
                .filter(|dir| !dir.is_empty())
                .map(|dir| RadicaleDir::new(dir).user(&address))
        })
        .flatten();
    let plan = Plan {
        format,
        maildir: mailbox_dir,
        folders: export.folders.0.clone(),
        since: export.since.map(Timestamp::as_second),
        dav,
        calendars: export.calendars,
        contacts: export.contacts,
        top,
        out: Path::new(&exports.exports_dir).join(&file_name),
    };
    update!(export {
        file_name: Some(file_name),
        step: Some("Reading the mailbox".to_owned()),
    })
    .await?;

    let built = run(plan, export).await?;
    let expires_at = laravel::now().timestamp() + KEEP_HOURS.hours();
    update!(export {
        status: ExportStatus::Ready,
        percent: 100,
        step: None::<String>,
        bytes: Some(i64::try_from(built.bytes).unwrap_or(i64::MAX)),
        sha256: Some(built.sha256.clone()),
        contents: Some(contents(&built)),
        expires_at: Some(expires_at),
    })
    .await?;
    if built.skipped > 0 {
        tracing::info!(
            export_id = export.id,
            skipped = built.skipped,
            "messages deleted during the export were left out"
        );
    }
    Ok(())
}

/// Builds the file on a blocking thread and saves its progress for the dialog as it goes.
async fn run(plan: Plan, export: &mut MailExport) -> Result<Built, Failure> {
    let (sender, mut progress) = watch::channel(Progress::default());
    let mut building = std::pin::pin!(task::spawn_blocking(move || {
        archive::build(&plan, &mut |now| {
            sender.send_replace(now);
        })
    }));
    loop {
        task::select! {
            built = &mut building => return Ok(built.map_err(laravel::Error::from)??),
            changed = progress.changed() => {
                if changed.is_err() {
                    return Ok((&mut building).await.map_err(laravel::Error::from)??);
                }
                let now = progress.borrow_and_update().clone();
                update!(export {
                    percent: i16::from(now.percent),
                    step: Some(now.step),
                })
                .await?;
            }
        }
    }
}

async fn notice(export: &MailExport, from: &str) -> laravel::Result<Notice> {
    let by = match export.actor_id {
        Some(id) => User::query().filter(User::id.eq(id)).first().await?.map_or_else(
            || "Someone".to_owned(),
            |user| format!("{} ({})", user.name, user.email),
        ),
        None => "Someone".to_owned(),
    };
    Ok(Notice {
        mailbox: export.address.clone(),
        from: from.to_owned(),
        by,
        when: laravel::now().format("%a %-d %b %Y, %H:%M UTC"),
        format: export.format.label().to_owned(),
        folders: export.folders.0.iter().map(|id| maildir::name_of(id)).collect(),
        range: export.since.map_or_else(
            || "all mail".to_owned(),
            |since| format!("mail since {}", since.strftime("%-d %b %Y")),
        ),
        calendars: export.calendars,
        contacts: export.contacts,
    })
}

/// `10,371 messages, 2 calendars, 1 address book`.
fn contents(built: &Built) -> String {
    let plural = |count: u64, one: &str, many: &str| {
        let word = if count == 1 { one } else { many };
        format!("{} {word}", thousands(count))
    };
    let mut parts = vec![plural(built.messages, "message", "messages")];
    if built.calendars > 0 {
        parts.push(plural(built.calendars.into(), "calendar", "calendars"));
    }
    if built.address_books > 0 {
        parts.push(plural(built.address_books.into(), "address book", "address books"));
    }
    parts.join(", ")
}

fn thousands(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn truncate(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Deletes files whose day is up and marks them expired. Hourly.
#[derive(Debug, Queueable)]
pub struct ExpireExports;

#[job(name = "exports.expire", timeout = 5.minutes())]
impl ExpireExports {
    async fn handle(self, exports: Section<MailExports>) -> laravel::Result<()> {
        let now = laravel::now().timestamp();
        let due = MailExport::query()
            .filter(MailExport::status.eq(ExportStatus::Ready))
            .filter(MailExport::expires_at.lt(now))
            .get()
            .await?;
        for mut export in due {
            if let Some(path) = file_path(&exports, &export) {
                remove(path).await?;
            }
            update!(export {
                status: ExportStatus::Expired
            })
            .await?;
        }
        Ok(())
    }
}

/// Where an export's file is, if it has one.
#[must_use]
pub fn file_path(exports: &MailExports, export: &MailExport) -> Option<PathBuf> {
    export
        .file_name
        .as_deref()
        .map(|name| Path::new(&exports.exports_dir).join(name))
}

async fn remove(path: PathBuf) -> laravel::Result<()> {
    task::spawn_blocking(move || match std::fs::remove_file(&path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    })
    .await??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_read_as_people_write_them() {
        let built = Built {
            bytes: 1,
            sha256: String::new(),
            messages: 10_371,
            skipped: 0,
            calendars: 2,
            address_books: 1,
        };
        assert_eq!(contents(&built), "10,371 messages, 2 calendars, 1 address book");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_000_000), "1,000,000");
    }
}

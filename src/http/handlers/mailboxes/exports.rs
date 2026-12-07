use laravel::config::Section;
use laravel::db;
use laravel::db::Json as JsonColumn;
use laravel::model::create;
use laravel::prelude::*;
use laravel::task;
use laravel::validation::{ValidRequest, invalid};
use serde::{Deserialize, Serialize};

use crate::config::mailserver::{DashboardMailbox, MailExports, MailServer};
use crate::exports::maildir::{self, Summary};
use crate::jobs::BuildExport;
use crate::mailserver::Address;
use crate::models::{AuditAction, AuditLog, ExportFormat, ExportStatus, MailExport, Mailbox, MailboxPolicy, User};

/// What the export dialog needs when it opens.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportForm {
    /// Why exports can't be made here, if they can't.
    problem: Option<String>,
    folders: Vec<Summary>,
    /// Calendars and contacts can be added (Radicale's folder is mounted).
    dav: bool,
}

/// The folders with their counts and sizes, read from the Maildir as the dialog opens.
pub async fn create(
    Authenticated(user): Authenticated<User>,
    mailbox: Mailbox,
    exports: Section<MailExports>,
    server: Section<MailServer>,
    dashboard: Section<DashboardMailbox>,
) -> laravel::Result<Json<ExportForm>> {
    user.authorize(MailboxPolicy::update, &mailbox).await?;
    let address: Address = mailbox.address.parse()?;
    let dav = server.radicale_dir.as_deref().is_some_and(|dir| !dir.is_empty());
    let unavailable = |detail: &str| {
        Json(ExportForm {
            problem: Some(if user.is_admin() {
                detail.to_owned()
            } else {
                "Exports aren't set up on this server yet. Ask an admin.".to_owned()
            }),
            folders: Vec::new(),
            dav,
        })
    };
    let Some(dir) = exports.maildir(&address) else {
        return Ok(unavailable(
            "Mail data isn't mounted: set MAIL_DATA_DIR to DMS's /var/mail, read-only.",
        ));
    };
    if dashboard.credentials().is_none() {
        return Ok(unavailable(
            "The mailbox owner is emailed about every export, and the dashboard's own mailbox isn't set: set DASHBOARD_MAIL_LOGIN and DASHBOARD_MAIL_PASSWORD.",
        ));
    }
    let folders = task::spawn_blocking(move || maildir::summaries(&dir)).await??;
    Ok(Json(ExportForm {
        problem: None,
        folders,
        dav,
    }))
}

/// How far back the export reaches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Range {
    #[default]
    All,
    LastYear,
    LastMonth,
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewExport {
    format: ExportFormat,
    #[validate(max_items(500))]
    folders: Vec<String>,
    range: Range,
    calendars: bool,
    contacts: bool,
}

/// Starts an export: recorded in the audit log now; the job tells the mailbox owner, then
/// builds the file.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    mailbox: Mailbox,
    exports: Section<MailExports>,
    input: ValidRequest<NewExport>,
) -> laravel::Result<Redirect> {
    user.authorize(MailboxPolicy::update, &mailbox).await?;
    let (form, request) = input.into_parts();
    let address: Address = mailbox.address.parse()?;
    if form.folders.is_empty() {
        invalid!(folders => "Pick at least one folder.");
    }
    let Some(dir) = exports.maildir(&address) else {
        invalid!(folders => "Exports aren't set up on this server yet.");
    };
    let known = task::spawn_blocking(move || maildir::folders(&dir)).await??;
    let mut folders = Vec::with_capacity(form.folders.len());
    for id in form.folders {
        if !known.iter().any(|folder| folder.id == id) {
            invalid!(folders => "One of those folders is gone. Close this and open it again.");
        }
        if !folders.contains(&id) {
            folders.push(id);
        }
    }
    let since = match form.range {
        Range::All => None,
        Range::LastYear => Some(laravel::now().minus(365.days()).timestamp()),
        Range::LastMonth => Some(laravel::now().minus(30.days()).timestamp()),
    };

    db::transaction(async |_tx| {
        let export = create!(MailExport {
            mailbox_id: Some(mailbox.id),
            domain_id: Some(mailbox.domain_id),
            address: address.as_str(),
            actor_id: Some(user.id),
            format: form.format,
            folders: JsonColumn(folders.clone()),
            since,
            calendars: form.calendars,
            contacts: form.contacts,
            status: ExportStatus::Queued,
        })
        .await?;
        AuditLog::record(
            AuditAction::MailExported,
            address.as_str(),
            Some(mailbox.domain_id),
            &user,
            request.ip(),
        )
        .await?;
        BuildExport { export_id: export.id }.dispatch().await?;
        Ok(())
    })
    .await?;

    Ok(Redirect::back())
}

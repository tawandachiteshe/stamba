use laravel::auth::policy;
use laravel::db::Json;
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::exports::archive::Format;
use crate::models::{Domain, User};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    #[default]
    Mbox,
    Maildir,
    Eml,
}

impl ExportFormat {
    /// As the Settings list shows it.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Mbox => "mbox .zip",
            Self::Maildir => "Maildir .tar.gz",
            Self::Eml => ".eml .zip",
        }
    }
}

impl From<ExportFormat> for Format {
    fn from(format: ExportFormat) -> Self {
        match format {
            ExportFormat::Mbox => Self::Mbox,
            ExportFormat::Maildir => Self::Maildir,
            ExportFormat::Eml => Self::Eml,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ExportStatus {
    #[default]
    Queued,
    Building,
    /// The file waits for its one download.
    Ready,
    Failed,
    /// Downloaded once; the file is gone.
    Downloaded,
    /// Not downloaded within the day; the file is gone.
    Expired,
}

/// One mail export and, while it lasts, its file.
#[model(table = "exports")]
pub struct MailExport {
    pub id: u64,
    pub mailbox_id: Option<u64>,
    pub domain_id: Option<u64>,
    pub address: String,
    pub actor_id: Option<u64>,
    pub format: ExportFormat,
    /// Folder ids: `INBOX`, else the Maildir++ name such as `.Sent`.
    pub folders: Json<Vec<String>>,
    pub since: Option<Timestamp>,
    #[default]
    pub calendars: bool,
    #[default]
    pub contacts: bool,
    pub status: ExportStatus,
    #[default]
    pub percent: i16,
    pub step: Option<String>,
    /// The file's name in the exports folder, which is also the download's name.
    pub file_name: Option<String>,
    pub bytes: Option<i64>,
    pub sha256: Option<String>,
    /// `10,371 messages, 2 calendars, 1 address book`.
    pub contents: Option<String>,
    pub error: Option<String>,
    pub expires_at: Option<Timestamp>,
    pub downloaded_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Admins may download any export; anyone else only one they made, of a domain they still own.
#[derive(Debug)]
pub struct MailExportPolicy;

#[policy]
impl MailExportPolicy {
    fn before(user: &User) -> Option<bool> {
        user.is_admin().then_some(true)
    }

    pub async fn view(user: &User, export: &MailExport) -> laravel::Result<bool> {
        if export.actor_id != Some(user.id) {
            return Ok(false);
        }
        let Some(domain_id) = export.domain_id else {
            return Ok(false);
        };
        user.domains().query().filter(Domain::id.eq(domain_id)).exists().await
    }
}

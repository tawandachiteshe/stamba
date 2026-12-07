pub mod download;

use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{ExportFormat, ExportStatus, MailExport, User};

/// What a mail-export row says: the export dialog follows one while it builds.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportRow {
    pub id: u64,
    pub address: String,
    pub format: ExportFormat,
    pub format_label: &'static str,
    pub status: ExportStatus,
    pub percent: i16,
    pub step: Option<String>,
    pub file_name: Option<String>,
    pub bytes: Option<i64>,
    pub sha256: Option<String>,
    pub contents: Option<String>,
    /// Why it failed; server details only for admins (HANDOFF §6).
    pub error: Option<String>,
    pub expires_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

impl ExportRow {
    #[must_use]
    pub fn new(export: MailExport, admin: bool) -> Self {
        let error = (export.status == ExportStatus::Failed).then(|| {
            if admin {
                export.error.unwrap_or_default()
            } else {
                "The export failed. An admin can see why in the server's log.".to_owned()
            }
        });
        Self {
            id: export.id,
            address: export.address,
            format: export.format,
            format_label: export.format.label(),
            status: export.status,
            percent: export.percent,
            step: export.step,
            file_name: export.file_name,
            bytes: export.bytes,
            sha256: export.sha256,
            contents: export.contents,
            error,
            expires_at: export.expires_at,
            created_at: export.created_at,
        }
    }
}

/// The user's own exports from the last day that the dialog may still show: building, ready
/// to download, or failed.
pub async fn recent(user: &User) -> laravel::Result<Vec<ExportRow>> {
    let since = laravel::now().timestamp() - 24.hours();
    Ok(MailExport::query()
        .filter(MailExport::actor_id.eq(user.id))
        .filter(MailExport::created_at.gt(since))
        .filter(MailExport::status.is_in([
            ExportStatus::Queued,
            ExportStatus::Building,
            ExportStatus::Ready,
            ExportStatus::Failed,
        ]))
        .order_by(MailExport::id.desc())
        .get()
        .await?
        .into_iter()
        .map(|export| ExportRow::new(export, user.is_admin()))
        .collect())
}

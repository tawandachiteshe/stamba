use laravel::config::Section;
use laravel::http::File;
use laravel::model::update;
use laravel::prelude::*;

use crate::config::mailserver::MailExports;
use crate::jobs::export_file;
use crate::models::{ExportStatus, MailExport, MailExportPolicy, User};

/// The export's file, once (HANDOFF §3). The row is marked downloaded before the file is sent,
/// so a second click, or a second tab, gets 410; the file is deleted once it has been sent.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    export: MailExport,
    exports: Section<MailExports>,
) -> laravel::Result<File> {
    user.authorize(MailExportPolicy::view, &export).await?;
    let now = laravel::now().timestamp();
    let claimed = update!(MailExport::query()
        .filter(MailExport::id.eq(export.id))
        .filter(MailExport::status.eq(ExportStatus::Ready))
        .filter(MailExport::expires_at.gt(now)) {
        status: ExportStatus::Downloaded,
        downloaded_at: Some(now),
    })
    .await?;
    let (1, Some(path), Some(name)) = (claimed, export_file(&exports, &export), export.file_name.clone()) else {
        return Err(laravel::abort(410));
    };
    let path = std::path::absolute(path)?;
    Ok(File::download(path).name(name).delete_after_send())
}

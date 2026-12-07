use std::io;

use laravel::config::Section;
use laravel::http::File;
use laravel::model::update;
use laravel::prelude::*;
use laravel::task;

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
    let path = export_file(&exports, &export).map(std::path::absolute).transpose()?;
    if let Some(path) = path.clone()
        && export.status == ExportStatus::Ready
        && !task::spawn_blocking(move || path.is_file()).await?
    {
        // Built by a worker that doesn't share EXPORTS_DIR with this web process. Left ready, so
        // it downloads once the volume is shared.
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the export file isn't in EXPORTS_DIR on the web server",
        )
        .into());
    }
    let now = laravel::now().timestamp();
    let claimed = update!(MailExport::query()
        .filter(MailExport::id.eq(export.id))
        .filter(MailExport::status.eq(ExportStatus::Ready))
        .filter(MailExport::expires_at.gt(now)) {
        status: ExportStatus::Downloaded,
        downloaded_at: Some(now),
    })
    .await?;
    let (1, Some(path), Some(name)) = (claimed, path, export.file_name.clone()) else {
        return Err(laravel::abort(410));
    };
    Ok(File::download(path).name(name).delete_after_send())
}

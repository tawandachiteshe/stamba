use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use super::admin_only;
use crate::http::handlers::exports::ExportRow;
use crate::models::{MailExport, User};

/// How far back the list goes (Settings.dc.html).
const SHOWN_DAYS: i64 = 7;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    #[serde(flatten)]
    export: ExportRow,
    /// Who made it; `None` once their login is removed.
    by: Option<String>,
}

/// Every export of the last week, whoever made it.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    admin_only(&user)?;
    let since = laravel::now().minus(SHOWN_DAYS.days()).timestamp();
    let names: HashMap<u64, String> = User::query()
        .get()
        .await?
        .into_iter()
        .map(|person| (person.id, person.name))
        .collect();
    let rows: Vec<Row> = MailExport::query()
        .filter(MailExport::created_at.gt(since))
        .order_by(MailExport::id.desc())
        .get()
        .await?
        .into_iter()
        .map(|export| Row {
            by: export.actor_id.and_then(|id| names.get(&id).cloned()),
            export: ExportRow::new(export, true),
        })
        .collect();
    Ok(inertia::render("Settings/Exports", props! { exports => rows }))
}

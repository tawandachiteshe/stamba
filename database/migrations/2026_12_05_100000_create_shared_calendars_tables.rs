use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // A calendar made from the dashboard in a mailbox's Radicale storage, to share with others.
    tx.schema()
        .create("shared_calendars", |table| {
            table.id();
            table.foreign_id("mailbox_id").constrained().cascade_on_delete();
            table.string("name").length(60);
            // The folder under the owner in Radicale: `team` in `/tawanda@chiteshe.co.zw/team/`.
            table.string("path").length(40);
            table.unique(["mailbox_id", "path"]);
            table.foreign_id("created_by").nullable().references("users").null_on_delete();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("calendar_shares", |table| {
            table.id();
            table.foreign_id("shared_calendar_id").constrained().cascade_on_delete();
            table.foreign_id("mailbox_id").constrained().cascade_on_delete();
            table.string("permission").length(8);
            table.unique(["shared_calendar_id", "mailbox_id"]);
            table.foreign_id("created_by").nullable().references("users").null_on_delete();
            table.timestamps();
        })
        .await
}

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // One meeting invite that reached a mailbox, and what was done with it (Calendars.dc.html,
    // Meeting invites). Kept after the mailbox is deleted, like the audit log.
    tx.schema()
        .create("invite_events", |table| {
            table.id();
            table.foreign_id("mailbox_id").nullable().constrained().null_on_delete();
            table.string("recipient");
            table.string("sender").nullable();
            table.string("organizer").nullable();
            table.string("uid").length(255).nullable();
            table.string("method").length(16).nullable();
            table.string("summary").length(500).nullable();
            table.string("starts").length(80).nullable();
            table.string("result").length(16);
            table.string("note").length(255).nullable();
            table.string("queue_id").length(32).nullable();
            table.timestamps();
            table.index(["created_at"]);
        })
        .await
}

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Invites the dashboard put in a Personal calendar, with the last answer the organiser knows
    // of, so a new answer made in any app can be sent on (HANDOFF §4, replies).
    tx.schema()
        .create("invite_answers", |table| {
            table.id();
            table.foreign_id("mailbox_id").constrained().cascade_on_delete();
            table.string("uid").length(255);
            table.string("attendee");
            table.string("organizer");
            table.string("summary").length(500).nullable();
            table.string("starts").length(80).nullable();
            table.string("partstat").length(16);
            table.timestamp("answered_at").nullable();
            table.timestamps();
            table.unique(["mailbox_id", "uid"]);
        })
        .await
}

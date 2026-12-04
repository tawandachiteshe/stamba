use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // The API submits as the sender's own login (HANDOFF §5), so it needs the password back:
    // encrypted with the app key, like DKIM private keys.
    tx.schema()
        .alter("senders", |table| {
            table.text("smtp_password").nullable();
        })
        .await?;
    // One row per email accepted by `POST /api/v1/emails`.
    tx.schema()
        .create("send_events", |table| {
            table.id();
            // `em_…`, what the API answers with.
            table.string("public_id").length(40).unique();
            table.foreign_id("sender_id").constrained();
            table.string("from_address");
            table.text("recipients");
            table.string("subject").length(500);
            table.string("status").length(16);
            // Postfix's queue ID from the final reply, linking the send to its Logs row.
            table.string("queue_id").length(32).nullable();
            table.string("reply").length(500).nullable();
            table.integer("attempts").default(0);
            table.timestamp("submitted_at").nullable();
            table.timestamps();
            table.index(["sender_id", "created_at"]);
        })
        .await
}

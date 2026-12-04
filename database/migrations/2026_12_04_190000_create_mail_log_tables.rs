use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // One row per message the server handled, built from its mail.log and rspamd.log lines.
    tx.schema()
        .create("mail_messages", |table| {
            table.id();
            // NULL when Postfix refused it before queueing (unknown user, bad HELO).
            table.string("queue_id").length(16).nullable().index();
            table.timestamp("received_at").index();
            table.enumeration("direction", ["incoming", "outgoing"]);
            table.string("sender").nullable();
            table.string("subject").length(500).nullable();
            table.big_integer("size").nullable();
            table.string("client").nullable();
            table.string("sasl_username").nullable();
            table.string("spam_verdict").nullable();
            table.string("checks").nullable();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("mail_deliveries", |table| {
            table.id();
            table.foreign_id("mail_message_id").constrained().cascade_on_delete();
            table.string("recipient");
            table.enumeration("status", ["sent", "deferred", "bounced", "expired", "rejected"]);
            table.string("relay").nullable();
            table.text("reply").nullable();
            table.integer("attempts").default(1);
            table.timestamp("attempted_at");
            table.unique(["mail_message_id", "recipient"]);
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("failed_logins", |table| {
            table.id();
            table.timestamp("at").index();
            // As typed; may be empty or not an address at all.
            table.string("address");
            table.string("protocol").length(8);
            table.string("ip").length(45).nullable();
            table.integer("attempts").default(1);
            table.timestamps();
        })
        .await
}

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Mail exports (HANDOFF §3). A row outlives its mailbox and its maker, so the Settings list
    // can still say what was exported and by whom; the file itself goes after one download or
    // 24 hours.
    tx.schema()
        .create("exports", |table| {
            table.id();
            table.foreign_id("mailbox_id").nullable().references("mailboxes").null_on_delete();
            table.foreign_id("domain_id").nullable().references("domains").null_on_delete();
            table.string("address");
            table.foreign_id("actor_id").nullable().references("users").null_on_delete();
            table.string("format").length(16);
            table.jsonb("folders");
            table.timestamp("since").nullable();
            table.boolean("calendars").default(false);
            table.boolean("contacts").default(false);
            table.string("status").length(16);
            table.small_integer("percent").default(0);
            table.string("step").length(120).nullable();
            table.string("file_name").nullable();
            table.big_integer("bytes").nullable();
            table.string("sha256").length(64).nullable();
            table.string("contents").length(200).nullable();
            table.string("error").length(500).nullable();
            table.timestamp("expires_at").nullable();
            table.timestamp("downloaded_at").nullable();
            table.timestamps();
            table.index(["status"]);
        })
        .await
}

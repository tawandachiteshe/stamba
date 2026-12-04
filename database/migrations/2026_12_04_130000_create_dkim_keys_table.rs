use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("dkim_keys", |table| {
            table.id();
            table.foreign_id("domain_id").constrained().cascade_on_delete();
            table.string("selector").length(63);
            table.integer("bits");
            table
                .enumeration("status", ["publishing", "active", "retiring", "retired"])
                .default("publishing");
            table.text("public_key");
            table.text("private_key");
            table.timestamp("activated_at").nullable();
            table.timestamp("retire_at").nullable();
            table.timestamps();

            table.unique(["domain_id", "selector"]);
        })
        .await
}

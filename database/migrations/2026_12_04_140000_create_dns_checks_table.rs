use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("dns_checks", |table| {
            table.id();
            table.foreign_id("domain_id").constrained().cascade_on_delete();
            table.string("purpose").length(20);
            table.string("record_type").length(10);
            table.string("host");
            table.boolean("required");
            table.text("expected");
            table.text("found").nullable();
            table.enumeration("status", ["found", "pending", "mismatch"]).default("pending");
            table.text("hint").nullable();
            table.timestamp("checked_at");
            table.timestamps();

            table.index(["domain_id", "checked_at"]);
        })
        .await?;

    // Where the domain's DNS is hosted, as the last check found it ("Cloudflare").
    tx.schema()
        .alter("domains", |table| {
            table.string("dns_host").nullable();
        })
        .await
}

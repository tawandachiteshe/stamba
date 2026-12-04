use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("mailboxes", |table| {
            table.id();
            // No cascade: a domain with mailboxes can't be deleted until they are.
            table.foreign_id("domain_id").constrained();
            table.string("local_part").length(64);
            table.string("address").unique();
            table.string("display_name").nullable();
            table.integer("quota_gb");
            table.enumeration("status", ["active", "suspended"]).default("active");
            table.timestamp("last_login_at").nullable();
            table.string("last_client").nullable();
            table.foreign_id("created_by").nullable().references("users").null_on_delete();
            table.timestamps();
        })
        .await
}

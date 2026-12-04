use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("audit_logs", |table| {
            table.id();
            table
                .foreign_id("actor_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table.string("action").length(64);
            table.string("subject");
            table
                .foreign_id("domain_id")
                .nullable()
                .references("domains")
                .null_on_delete();
            table.ip_address("ip_address").nullable();
            table.string("request_id").length(64).nullable();
            table.timestamps();

            table.index(["domain_id", "created_at"]);
            table.index(["actor_id", "created_at"]);
        })
        .await
}

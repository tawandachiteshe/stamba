use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("domains", |table| {
            table.id();
            table.string("name").length(253).unique();
            table.string("catch_all").length(254).nullable();
            table.integer("quota_gb");
            table
                .foreign_id("created_by")
                .nullable()
                .references("users")
                .null_on_delete();
            table.timestamps();
        })
        .await
}

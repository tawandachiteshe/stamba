use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("job_runs", |table| {
            table.id();
            table.string("operation").length(64);
            table.string("subject");
            table
                .enumeration("status", ["queued", "applying", "done", "failed"])
                .default("queued");
            table.text("message").nullable();
            table
                .foreign_id("actor_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table.string("request_id").length(64).nullable();
            table.timestamps();

            table.index(["status", "created_at"]);
        })
        .await
}

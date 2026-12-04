use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mailboxes", |table| {
            table.timestamp("suspended_at").nullable();
            // Why it was suspended, in the admin's words; shown on the row and in Logs.
            table.string("suspended_reason").length(200).nullable();
        })
        .await
}

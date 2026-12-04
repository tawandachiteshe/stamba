use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // `api` for POST /api/v1/emails, `test` for the sender page's "Send a test email".
    tx.schema()
        .alter("send_events", |table| {
            table.string("via").length(8).default("api");
        })
        .await
}

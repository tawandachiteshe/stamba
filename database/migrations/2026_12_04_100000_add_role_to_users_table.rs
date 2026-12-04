use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table
                .enumeration("role", ["admin", "domain_owner"])
                .default("domain_owner");
        })
        .await
}

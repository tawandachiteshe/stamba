use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // People are invited from Settings and choose their own password from a link. Only the
    // link's SHA-256 is kept, so a database dump can't be used to accept an invitation.
    tx.schema()
        .alter("users", |table| {
            table.string("invitation_token").length(64).nullable().unique();
            table.timestamp("invited_at").nullable();
            table.timestamp("last_active_at").nullable();
        })
        .await
}

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // One app or website that sends through the server: a send-only DMS login plus an API key.
    tx.schema()
        .create("senders", |table| {
            table.id();
            table.foreign_id("domain_id").constrained();
            table.string("name").length(80);
            // The SMTP username, also the DMS account: `contact-form@harare-bakehouse.com`.
            table.string("login").unique();
            // SHA-256 of the key, hex. The key itself is shown once and never stored.
            table.string("api_key_hash").length(64).unique();
            table.string("api_key_last4").length(4);
            table.timestamp("keys_rotated_at");
            table.integer("limit_hour");
            table.integer("limit_day");
            table.timestamp("revoked_at").nullable();
            table.foreign_id("created_by").nullable().references("users").null_on_delete();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("sender_from_addresses", |table| {
            table.id();
            table.foreign_id("sender_id").constrained().cascade_on_delete();
            table.string("address");
            table.unique(["sender_id", "address"]);
            table.timestamps();
        })
        .await
}

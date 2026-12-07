use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("blocklist_checks", |table| {
            table.id();
            // The list's DNS zone, such as `zen.spamhaus.org`.
            table.string("zone").unique();
            table.string("address");
            table.timestamp("listed_since").nullable();
            // Whether the admins' last email about this list said it was listed.
            table.boolean("alerted").default(false);
            table.timestamp("answered_at");
            table.timestamps();
        })
        .await
}

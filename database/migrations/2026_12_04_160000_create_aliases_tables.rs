use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("aliases", |table| {
            table.id();
            // No cascade: deleting a domain removes its aliases from the mail server one by one.
            table.foreign_id("domain_id").constrained();
            // NULL for the domain's catch-all.
            table.string("local_part").length(64).nullable();
            // As the mail server keys it: `info@example.com`, or `@example.com` for a catch-all.
            table.string("address").unique();
            table.foreign_id("created_by").nullable().references("users").null_on_delete();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("alias_destinations", |table| {
            table.id();
            table.foreign_id("alias_id").constrained().cascade_on_delete();
            table.string("address");
            table.unique(["alias_id", "address"]);
            table.timestamps();
        })
        .await?;

    // The catch-all used to live on the domain; it is an alias like any other now.
    tx.query(
        "INSERT INTO aliases (domain_id, local_part, address, created_by, created_at, updated_at) \
         SELECT id, NULL, '@' || name, created_by, created_at, updated_at FROM domains WHERE catch_all IS NOT NULL",
    )
    .statement()
    .await?;
    tx.query(
        "INSERT INTO alias_destinations (alias_id, address, created_at, updated_at) \
         SELECT aliases.id, domains.catch_all, aliases.created_at, aliases.updated_at \
         FROM aliases JOIN domains ON domains.id = aliases.domain_id WHERE domains.catch_all IS NOT NULL",
    )
    .statement()
    .await?;
    tx.schema()
        .alter("domains", |table| {
            table.drop_column("catch_all");
        })
        .await
}

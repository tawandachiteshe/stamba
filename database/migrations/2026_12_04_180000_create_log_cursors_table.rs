use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("log_cursors", |table| {
            table.id();
            // Which log, such as `mail.log`.
            table.string("name").unique();
            table.big_integer("inode");
            table.big_integer("offset");
            table.timestamps();
        })
        .await
}

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("pages", |table| {
            table.id();
            table.json("title");
            table.json("slug").nullable();
            table.timestamps();
        })
        .await
}

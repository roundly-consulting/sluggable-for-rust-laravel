use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("readme_posts", |table| {
            table.id();
            table.string("title");
            table.string("slug").default("");
        })
        .await
}

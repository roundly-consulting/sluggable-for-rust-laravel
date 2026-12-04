use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("readme_posts", |table| {
            table.id();
            table.string("title");
            table.string("slug").default("");
        })
        .await
}

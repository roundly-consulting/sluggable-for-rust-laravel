use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("pages", |table| {
            table.id();
            table.json("title");
            table.json("slug").nullable();
            table.timestamps();
        })
        .await
}

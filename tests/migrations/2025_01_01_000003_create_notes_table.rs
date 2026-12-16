use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("notes", |table| {
            table.id();
            table.string("title").nullable();
            table.integer("rank").nullable();
            table.json("label").nullable();
            table.string("slug").nullable();
            table.timestamps();
        })
        .await
}

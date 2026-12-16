use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("codes", |table| {
            table.string("id").primary();
            table.string("title");
            table.string("slug").default("");
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("tickets", |table| {
            table.uuid("id").primary();
            table.string("title");
            table.string("slug").default("");
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("lots", |table| {
            table.ulid("id").primary();
            table.string("title");
            table.string("slug").default("");
            table.timestamps();
        })
        .await
}

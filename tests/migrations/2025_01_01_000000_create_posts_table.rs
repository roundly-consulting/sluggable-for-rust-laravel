use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("posts", |table| {
            table.id();
            table.string("title");
            table.string("slug").default("");
            table.big_integer("team_id").nullable();
            table.boolean("published").default(false);
            table.timestamps();
            table.soft_deletes();
        })
        .await
}

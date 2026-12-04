use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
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

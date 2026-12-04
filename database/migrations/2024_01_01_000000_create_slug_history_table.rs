//! Retired slugs, column for column the PHP twin's `create_slug_history_table.php`
//! (`numericMorphs` + `auditable()`: timestamps and soft deletes).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("slug_history", |table| {
            table.id();
            table.string("sluggable_type");
            table.big_integer("sluggable_id").unsigned();
            table.index(["sluggable_type", "sluggable_id"]);
            table.string("column").length(64);
            table.string("locale").length(35).default("");
            table.string("slug").length(255);
            table.timestamps();
            table.soft_deletes();

            table.index(["sluggable_type", "column", "locale", "slug"]).name("slug_history_lookup_index");
            table
                .unique(["sluggable_type", "sluggable_id", "column", "locale", "slug"])
                .name("slug_history_entry_unique");
        })
        .await
}

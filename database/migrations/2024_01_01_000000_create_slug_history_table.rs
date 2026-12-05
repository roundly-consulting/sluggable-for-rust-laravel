//! Retired slugs, column for column the PHP twin's `create_slug_history_table.php`
//! (`numericMorphs` + `auditable()`: timestamps and soft deletes).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("slug_history", |table| {
            table.id();
            // `SLUGGABLE_KEY_TYPE`: the crate's `uuid-keys` / `ulid-keys` feature picks the column.
            #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
            {
                table.string("sluggable_type");
                table.big_integer("sluggable_id").unsigned();
                table.index(["sluggable_type", "sluggable_id"]);
            }
            #[cfg(feature = "uuid-keys")]
            table.uuid_morphs("sluggable");
            #[cfg(feature = "ulid-keys")]
            table.ulid_morphs("sluggable");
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

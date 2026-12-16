use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

/// A slug a model had before: the PHP twin's `slug_history` row.
///
/// `sluggable_type` is the model's morph name, `locale` is `''` for a string slug. A soft-deleted
/// entry (pruned) no longer redirects, but comes back when the model takes the slug again.
#[model(table = "slug_history")]
pub struct SlugHistory {
    /// The key.
    pub id: i64,
    /// The model's morph name.
    pub sluggable_type: String,
    /// The model's key: an integer, or a UUID / ULID with the `uuid-keys` / `ulid-keys` feature.
    pub sluggable_id: super::HistoryId,
    /// The slug column.
    pub column: String,
    /// The locale, `''` for a string slug.
    #[default]
    pub locale: String,
    /// The retired slug.
    pub slug: String,
    /// When the entry was recorded.
    pub created_at: Option<Timestamp>,
    /// When the entry last changed.
    pub updated_at: Option<Timestamp>,
    /// When the entry was pruned.
    pub deleted_at: Option<Timestamp>,
}

/// Fake history entries.
#[factory(SlugHistory)]
pub struct SlugHistoryFactory;

impl SlugHistoryFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<SlugHistory> {
        create!(SlugHistory {
            sluggable_type: "post",
            sluggable_id: history_id(fake),
            column: "slug",
            locale: "",
            slug: fake.slug(),
        })
    }
}

#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
fn history_id(fake: &mut Faker) -> super::HistoryId {
    fake.number(1..=1000_i64)
}

#[cfg(feature = "uuid-keys")]
fn history_id(fake: &mut Faker) -> super::HistoryId {
    fake.uuid()
}

#[cfg(feature = "ulid-keys")]
fn history_id(fake: &mut Faker) -> super::HistoryId {
    fake.ulid().into()
}

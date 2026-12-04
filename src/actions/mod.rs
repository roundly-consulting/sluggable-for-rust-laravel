//! The package's use cases. The manager calls them; call them directly when you need one
//! without the container.

mod ensure_slug_indexes;
mod find_by_slug;
mod find_duplicate_slugs;
mod generate_slug;
mod generate_slugs;
mod order_by_slug_preference;
mod prune_slug_history;
mod queue_slug_regeneration;
mod record_slug_history;
mod regenerate_slugs;
mod resolve_slug_from_history;
mod where_slug;

pub(crate) use find_by_slug::{current_slug, live};

pub use ensure_slug_indexes::EnsureSlugIndexes;
pub use find_by_slug::FindBySlug;
pub use find_duplicate_slugs::FindDuplicateSlugs;
pub use generate_slug::GenerateSlug;
pub use generate_slugs::GenerateSlugs;
pub use order_by_slug_preference::OrderBySlugPreference;
pub use prune_slug_history::PruneSlugHistory;
pub use queue_slug_regeneration::QueueSlugRegeneration;
pub(crate) use record_slug_history::RecordSlugHistory;
pub use regenerate_slugs::RegenerateSlugs;
pub use resolve_slug_from_history::ResolveSlugFromHistory;
pub use where_slug::WhereSlug;

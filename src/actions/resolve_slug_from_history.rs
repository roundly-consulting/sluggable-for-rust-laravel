use package_toolkit_for_rust_laravel::database::SoftDeletable;

use crate::SluggableError;
use crate::actions::find_by_slug::live;
use crate::definition::ResolvedDefinition;
use crate::models::SlugHistory;

/// Entries a history lookup reads, newest first.
const CANDIDATES: u64 = 50;

/// Finds the model that used to have a slug: the PHP twin's `ResolveSlugFromHistoryAction`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ResolveSlugFromHistory;

impl ResolveSlugFromHistory {
    /// The action.
    pub const fn new() -> Self {
        Self
    }

    /// The newest model (of the 50 newest entries) whose `definition` slug was `slug`, in `locale`
    /// or any locale. Pruned entries and soft-deleted models (`M`'s `SoftDeletable` column or the
    /// definition's) don't match.
    ///
    /// # Errors
    ///
    /// A failing query.
    pub async fn execute<M: SoftDeletable>(
        &self,
        definition: &ResolvedDefinition<M>,
        slug: &str,
        locale: Option<&str>,
    ) -> Result<Option<M>, SluggableError> {
        let mut entries = SlugHistory::query()
            .filter(SlugHistory::sluggable_type.eq(M::META.morph))
            .filter(SlugHistory::column.eq(definition.column_name()))
            .filter(SlugHistory::slug.eq(slug))
            .filter(SlugHistory::deleted_at.is_null());
        if let Some(locale) = locale {
            entries = entries.filter(SlugHistory::locale.eq(locale));
        }
        let keys: Vec<crate::models::HistoryId> = entries
            .order_by(SlugHistory::id.desc())
            .limit(CANDIDATES)
            .pluck(SlugHistory::sluggable_id)
            .await?;
        if keys.is_empty() {
            return Ok(None);
        }
        let visible = live::<M>(definition)
            .filter(laravel::db::col(M::META.key.name()).is_in(keys.clone()))
            .get()
            .await?;
        Ok(keys.iter().find_map(|key| {
            visible
                .iter()
                // Through the history's own key type, so a key read in another case still matches.
                .find(|candidate| crate::models::history_id::<M>(M::META.key.get(candidate)).is_ok_and(|id| id == *key))
                .cloned()
        }))
    }
}

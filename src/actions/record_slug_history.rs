use laravel::model::{Model, create, update};

use crate::SluggableError;
use crate::data::SlugChange;
use crate::definition::ResolvedDefinition;
use crate::models::{SlugHistory, history_id};
use crate::state;

/// Keeps the slugs a model replaced: the previous slug goes to the history (or an older entry
/// for it comes back), and an entry for the slug the model holds now is removed.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RecordSlugHistory;

impl RecordSlugHistory {
    /// The action.
    pub(crate) const fn new() -> Self {
        Self
    }

    /// Records `changes` of `model`, for the definitions that keep history.
    ///
    /// # Errors
    ///
    /// [`SluggableError::UnsupportedKey`] for a non-integer key, or a failing query.
    pub(crate) async fn execute<M: Model>(
        &self,
        model: &M,
        definitions: &[ResolvedDefinition<M>],
        changes: &[SlugChange],
    ) -> Result<(), SluggableError> {
        let force = state::is_forcing_history();
        let recorded: Vec<&SlugChange> = changes
            .iter()
            .filter(|change| {
                change.previous.is_some()
                    && (force
                        || definitions
                            .iter()
                            .any(|definition| definition.column_name() == change.column && definition.keep_history))
            })
            .collect();
        if recorded.is_empty() {
            return Ok(());
        }
        let id = history_id::<M>(M::META.key.get(model))?;
        for change in recorded {
            let Some(previous) = change.previous.clone() else {
                continue;
            };
            let locale = change.locale.clone().unwrap_or_default();
            let entries = || {
                SlugHistory::query()
                    .filter(SlugHistory::sluggable_type.eq(M::META.morph))
                    .filter(SlugHistory::sluggable_id.eq(id))
                    .filter(SlugHistory::column.eq(change.column.as_str()))
                    .filter(SlugHistory::locale.eq(locale.as_str()))
            };
            entries()
                .filter(SlugHistory::slug.eq(change.current.as_str()))
                .delete()
                .await?;
            if previous == change.current {
                continue;
            }
            if let Some(mut entry) = entries()
                .filter(SlugHistory::slug.eq(previous.as_str()))
                .first()
                .await?
            {
                update!(entry {
                    deleted_at: None,
                    created_at: laravel::now()
                })
                .await?;
                continue;
            }
            create!(SlugHistory {
                sluggable_type: M::META.morph,
                sluggable_id: id,
                column: change.column.as_str(),
                locale: locale.as_str(),
                slug: previous.as_str(),
            })
            .await?;
        }
        Ok(())
    }
}

//! The package's own models.

mod slug_history;

pub use slug_history::{SlugHistory, SlugHistoryFactory};

use laravel::model::Model;

use crate::SluggableError;

/// The history id of a model key: history stores bigint ids (uuid/ulid keys are not ported yet).
pub(crate) fn history_id<M: Model>(key: &M::Key) -> Result<i64, SluggableError> {
    key.to_string()
        .parse()
        .map_err(|_| SluggableError::UnsupportedKey(M::META.morph.to_owned()))
}

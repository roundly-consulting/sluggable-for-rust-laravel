use laravel::time::{Dates, ToSpan};

use crate::SluggableError;
use crate::models::SlugHistory;

/// Deletes history entries older than the given days: the PHP twin's `MassPrunable` history.
#[derive(Debug, Clone, Copy, Default)]
pub struct PruneSlugHistory;

impl PruneSlugHistory {
    /// The action.
    pub const fn new() -> Self {
        Self
    }

    /// Deletes entries recorded more than `days` days ago (`None` keeps everything) and returns
    /// how many went.
    ///
    /// # Errors
    ///
    /// A failing query.
    pub async fn execute(&self, days: Option<u32>) -> Result<u64, SluggableError> {
        let Some(days) = days else {
            return Ok(0);
        };
        let cutoff = laravel::now().minus(i64::from(days).days());
        Ok(SlugHistory::query()
            .filter(SlugHistory::deleted_at.is_null())
            .filter(SlugHistory::created_at.lt(cutoff))
            .delete()
            .await?)
    }
}

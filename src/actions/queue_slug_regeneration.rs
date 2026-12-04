use laravel::model::Model;
use package_toolkit_for_rust_laravel::database::query;

use crate::SluggableError;
use crate::data::RegenerateSlugsData;
use crate::jobs::RegenerateSlugsJob;

/// Queues a regeneration: one job per chunk of keys. The PHP twin's
/// `QueueSlugRegenerationAction`.
#[derive(Debug, Clone, Copy, Default)]
pub struct QueueSlugRegeneration;

impl QueueSlugRegeneration {
    /// The action.
    pub const fn new() -> Self {
        Self
    }

    /// Dispatches the jobs and returns how many.
    ///
    /// # Errors
    ///
    /// [`SluggableError::InvalidDefinition`] for a chunk below 1, a failing query or dispatch.
    pub async fn execute<M: Model>(&self, data: &RegenerateSlugsData) -> Result<usize, SluggableError> {
        if data.chunk < 1 {
            return Err(SluggableError::invalid(format!(
                "The regeneration chunk size must be at least 1, [{}] given.",
                data.chunk
            )));
        }
        let keys: Vec<String> = match &data.keys {
            Some(keys) => keys.clone(),
            None => query::<M>()
                .order_by(M::META.key.asc())
                .pluck(M::META.key)
                .await?
                .into_iter()
                .map(|key| key.to_string())
                .collect(),
        };
        let mut jobs = 0;
        for chunk in keys.chunks(data.chunk) {
            RegenerateSlugsJob {
                model: M::META.morph.to_owned(),
                data: data.for_keys(chunk.to_vec()),
            }
            .dispatch()
            .await?;
            jobs += 1;
        }
        Ok(jobs)
    }
}

//! The queued regeneration: one job per chunk of keys.

use laravel::queue::{Queueable, job};
use serde::{Deserialize, Serialize};

use crate::SluggableError;
use crate::data::RegenerateSlugsData;
use crate::registry;

/// Regenerates the slugs of one chunk of a model's rows (the PHP twin's `RegenerateSlugsJob`).
/// The model travels as its morph name and must be registered with
/// [`observe`](crate::observe) in the worker too.
#[derive(Debug, Clone, Serialize, Deserialize, Queueable)]
pub struct RegenerateSlugsJob {
    /// The model's morph name.
    pub model: String,
    /// The run, with the chunk's keys.
    pub data: RegenerateSlugsData,
}

#[job]
impl RegenerateSlugsJob {
    async fn handle(self) -> laravel::Result<()> {
        let entry = registry::find(&self.model).ok_or_else(|| unknown(&self.model))?;
        (entry.regenerate)(self.data).await?;
        Ok(())
    }
}

/// The error for a morph name no model registered.
pub(crate) fn unknown(model: &str) -> SluggableError {
    SluggableError::invalid(format!(
        "[{model}] is not a registered sluggable model; register it with sluggable_for_rust_laravel::observe::<Model>()."
    ))
}

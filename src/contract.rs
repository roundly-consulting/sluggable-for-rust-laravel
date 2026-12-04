use std::sync::Arc;

use package_toolkit_for_rust_laravel::async_trait;

use crate::SluggableError;
use crate::locales::SlugLocales;

/// The package's model-independent API, as registered in the container. Model-scoped work goes
/// through [`SluggableManager::model`](crate::SluggableManager::model) (generic, so not on this
/// trait).
#[async_trait]
pub trait SluggableApi: Send + Sync {
    /// Slugifies `text` with the configured format: `language` (default: config) picks the
    /// transliteration, `separator` (default: config) must be 1–3 of `-._~`.
    ///
    /// # Errors
    ///
    /// [`SluggableError::InvalidDefinition`] for an invalid separator.
    fn slugify(&self, text: &str, language: Option<&str>, separator: Option<&str>) -> Result<String, SluggableError>;

    /// The locales locale-map slugs use.
    async fn locales(&self) -> Arc<dyn SlugLocales>;

    /// Whether slugs are generated right now (false inside `without_generation`).
    fn is_generation_enabled(&self) -> bool;

    /// Whether slug locks are lifted right now (inside `unlocked`).
    fn is_unlocked(&self) -> bool;

    /// Deletes history entries older than `sluggable.history.prune_after_days` and returns how
    /// many went (none while the setting is unset).
    ///
    /// # Errors
    ///
    /// A failing query.
    async fn prune_history(&self) -> Result<u64, SluggableError>;
}

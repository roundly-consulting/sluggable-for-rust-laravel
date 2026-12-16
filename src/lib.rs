//! Sluggable for Laravel Rust: URL slugs for your models, byte-identical to the PHP twin's.
//!
//! - Generation on create and update from one or more source columns, with transliteration
//!   (per language), separators, length and word limits, dictionaries and reserved words.
//! - Uniqueness globally, per scope column or per closure, with sequential, random or custom
//!   suffixes, soft-delete awareness and a collision retry.
//! - Locale-map slugs (`{"en": "hello", "sk": "ahoj"}`) with fallback chains.
//! - Slug history with redirects, route resolution, validation rules, engine-native unique
//!   indexes and `sluggable:*` maintenance commands.
//!
//! The API comes in three layers that run the same code: the [`sluggable()`] helper
//! ([`SluggableApi`] from the container), [`SluggableManager`] (with the generic
//! [`ModelSlugs`] handle per model) and the [`actions`].
//!
//! ```ignore
//! Application::configure().with_providers(|providers| {
//!     providers.add(sluggable_for_rust_laravel::SluggableServiceProvider);
//! });
//! ```

use laravel::container::Inject;

mod ascii;
mod commands;
mod config;
mod contract;
pub mod data;
mod definition;
mod enums;
mod error;
mod events;
mod generator;
mod indexes;
mod jobs;
mod lifecycle;
mod locales;
mod manager;
mod models;
mod provider;
mod redirect;
mod registry;
mod retry;
mod row;
mod rules;
mod slugger;
mod state;
mod support;

pub mod actions;

pub use ascii::to_ascii;
pub use config::SluggableConfig;
pub use contract::SluggableApi;
pub use definition::{
    IntoScope, IntoSlugColumn, IntoSource, MapColumn, ResolvedDefinition, ScopePart, SlugColumn, SlugDefinition,
    SlugOptions, Source, SourceValue,
};
pub use enums::{
    ChangeReason, EmptySourcePolicy, KeyType, LocaleFallback, LocaleUniqueness, ManualSlugPolicy, RedirectStatus,
    RegenerationMode, SuffixStrategy, TargetLocales, Uniqueness, UpdatePolicy,
};
pub use error::SluggableError;
pub use events::{SlugChanged, SlugCollisionRetried, SlugsRegenerated};
pub use indexes::{
    Engine, PlannedIndex, SlugIndexReport, SlugIndexSpec, SlugStorage, index_name, live_column, locale_column, plan,
};
pub use jobs::RegenerateSlugsJob;
pub use lifecycle::{Sluggable, creating, observe, updating};
pub use locales::{ConfigSlugLocales, SlugLocales, is_locale};
pub use manager::{ModelSlugs, SluggableManager};
pub use models::{HistoryId, SlugHistory, SlugHistoryFactory, history_key_type};
pub use provider::SluggableServiceProvider;
pub use retry::retrying;
pub use row::{LocaleMap, LocaleMapValue, SlugRow};
pub use rules::{ScopeValue, UniqueSlug, ValidSlug};
pub use slugger::{CustomSlugger, SlugFormat, compose, is_normalized, is_reserved, is_safe_segment, slugify, truncate};

// Hosts read `SlugChanged::model` (`ModelRef`), call `label()`/`to_options()` on the enums
// (`Helpers`) and may implement `SluggableApi` (`async_trait`) without adding those crates.
pub use enums_for_rust_laravel::Helpers;
pub use package_toolkit_for_rust_laravel::async_trait;
/// The host-model soft-delete hook every [`Sluggable`] model implements (`impl SoftDeletable for Post {}`).
pub use package_toolkit_for_rust_laravel::database::SoftDeletable;
pub use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

/// The translation namespace: `sluggable::validation.unique`.
pub const NAMESPACE: &str = "sluggable";

/// The package's API, as registered in the container.
///
/// # Errors
///
/// [`NoApplication`](package_toolkit_for_rust_laravel::app::NoApplication) outside a running
/// application (never a panic), or a framework error when the provider isn't registered.
pub async fn sluggable() -> laravel::Result<Inject<dyn SluggableApi>> {
    package_toolkit_for_rust_laravel::app::resolve::<dyn SluggableApi>().await
}

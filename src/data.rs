//! The inputs and outputs of the actions.

use laravel::model::{Changes, Model};
use serde::{Deserialize, Serialize};

use crate::enums::{ChangeReason, RegenerationMode};
use crate::row::{LocaleMap, SlugRow};

/// What started a generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GenerationTrigger {
    /// A create.
    Creating,
    /// An update.
    Updating,
    /// An update that restores a soft-deleted row.
    Restoring,
    /// A call to regenerate.
    Manual,
    /// The regenerate command.
    Command,
}

/// Which locales of a locale-map slug a lookup reads.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum LocaleMatch {
    /// The definition's fallback chain from the current locale (`whereSlug` without a locale).
    #[default]
    Chain,
    /// One locale only.
    Only(String),
    /// Every locale a lookup may resolve (`whereSlugInAnyLocale`).
    Any,
}

/// One slug that changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlugChange {
    /// The slug column.
    pub column: String,
    /// The locale of a locale-map slug.
    pub locale: Option<String>,
    /// The slug before, if any.
    pub previous: Option<String>,
    /// The slug now.
    pub current: String,
    /// Why it changed.
    pub reason: ChangeReason,
}

/// The new value of one slug column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlugValue {
    /// A string slug (`None` clears it).
    Text(Option<String>),
    /// A locale map.
    Map(LocaleMap),
}

/// What a generation decided.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SlugGeneration {
    /// The slugs that changed, in definition order.
    pub changes: Vec<SlugChange>,
    /// The new value of every column that needs writing.
    pub(crate) writes: Vec<(&'static str, SlugValue)>,
}

/// A generation request: which row, why, and which columns and locales.
pub struct GenerateSlugsRequest<'a, M: Model> {
    pub(crate) row: SlugRow<'a, M>,
    pub(crate) key: Option<M::Key>,
    pub(crate) changes: Option<&'a Changes<M>>,
    pub(crate) trigger: GenerationTrigger,
    /// The regeneration mode of a regenerate run; `None` recomputes (never churns a suffix).
    pub(crate) mode: Option<RegenerationMode>,
    pub(crate) force: bool,
    pub(crate) columns: Option<Vec<String>>,
    pub(crate) locales: Option<Vec<String>>,
}

/// What a regeneration run covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
// One flag per PHP command option.
#[allow(clippy::struct_excessive_bools)]
pub struct RegenerateSlugsData {
    /// Only these slug columns (empty: every column).
    pub columns: Vec<String>,
    /// Only these locales of locale-map slugs (empty: every locale).
    pub locales: Vec<String>,
    /// Which slugs to rewrite.
    pub mode: RegenerationMode,
    /// Rows per chunk (1–10000).
    pub chunk: usize,
    /// Report only, write nothing.
    pub dry_run: bool,
    /// Record history even where a definition doesn't keep it.
    pub with_history: bool,
    /// Don't dispatch `SlugChanged`.
    pub without_events: bool,
    /// Rewrite locked slugs too.
    pub force: bool,
    /// Only rows with these keys.
    pub keys: Option<Vec<String>>,
}

impl Default for RegenerateSlugsData {
    fn default() -> Self {
        Self {
            columns: Vec::new(),
            locales: Vec::new(),
            mode: RegenerationMode::Missing,
            chunk: 500,
            dry_run: false,
            with_history: false,
            without_events: false,
            force: false,
            keys: None,
        }
    }
}

impl RegenerateSlugsData {
    /// The same run, for these keys only.
    #[must_use]
    pub fn for_keys(&self, keys: Vec<String>) -> Self {
        Self {
            keys: Some(keys),
            ..self.clone()
        }
    }
}

/// One slug a regeneration changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegeneratedSlug {
    /// The row's key.
    pub key: String,
    /// The change.
    pub change: SlugChange,
}

/// What a regeneration did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegenerationReport {
    /// Rows looked at.
    pub scanned: u64,
    /// Rows with a changed slug.
    pub changed: u64,
    /// Up to 20 of the changes.
    pub samples: Vec<RegeneratedSlug>,
}

/// A slug a unique index would reject: shared by several rows of one scope, or too long.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SlugDuplicate {
    /// The slug column.
    pub column: String,
    /// The locale of a locale-map slug.
    pub locale: Option<String>,
    /// The slug.
    pub slug: String,
    /// The scope columns and their values (`null` for a NULL column).
    pub scope: Vec<(String, serde_json::Value)>,
    /// The keys of the rows holding it.
    pub keys: Vec<String>,
    /// Whether the finding is a slug longer than `max_length`.
    pub over_length: bool,
}

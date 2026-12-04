//! The row a slug is generated from: a create's draft, a stored model, or the model as it was
//! before an update.

use std::collections::BTreeMap;

use laravel::db::{Decode, IntoExpr, Json};
use laravel::model::{__Json, Changes, Column, Draft};

/// A locale map column: `{"en": "hello", "sk": "ahoj"}`.
pub type LocaleMap = BTreeMap<String, String>;

/// The values a slug definition reads: sources, scope columns and the slug itself.
pub enum SlugRow<'a, M> {
    /// The columns a create is about to insert.
    Draft(&'a Draft<M>),
    /// A model as it is in memory.
    Model(&'a M),
    /// A model as it was before the update that is running.
    Original(&'a Changes<M>),
    /// No row: every column reads as unset (a validation rule without a model).
    Empty,
}

impl<M> Clone for SlugRow<'_, M> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<M> Copy for SlugRow<'_, M> {}

impl<M> std::fmt::Debug for SlugRow<'_, M> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Draft(_) => "SlugRow::Draft",
            Self::Model(_) => "SlugRow::Model",
            Self::Original(_) => "SlugRow::Original",
            Self::Empty => "SlugRow::Empty",
        })
    }
}

impl<'a, M> SlugRow<'a, M> {
    /// The row's value for `column`, or `None` when a draft doesn't set it.
    pub fn get<T: 'static>(&self, column: Column<M, T>) -> Option<&'a T> {
        match *self {
            Self::Draft(draft) => draft.get(column),
            Self::Model(model) => Some(column.get(model)),
            Self::Original(changes) => Some(changes.old(column)),
            Self::Empty => None,
        }
    }

    /// Whether the row is a create's draft (the model isn't stored yet).
    pub const fn is_draft(&self) -> bool {
        matches!(self, Self::Draft(_))
    }
}

/// A column a slug can be read from or written to, typed by its storage.
pub(crate) trait TextValue {
    fn text(&self) -> Option<String>;
}

impl TextValue for String {
    fn text(&self) -> Option<String> {
        Some(self.clone())
    }
}

impl TextValue for Option<String> {
    fn text(&self) -> Option<String> {
        self.clone()
    }
}

/// A column type that holds a locale map: `Json<LocaleMap>`, or another crate's map type such as
/// the translatable twin's `Translations` (the PHP twin's `ProvidesLocaleMaps` seam). Slug and
/// source columns of such a type are read and written through it.
pub trait LocaleMapValue: Clone + IntoExpr + Decode + __Json + Send + Sync + 'static {
    /// The map the value holds.
    fn to_locale_map(&self) -> LocaleMap;

    /// The value holding `map`.
    fn from_locale_map(map: LocaleMap) -> Self;
}

impl LocaleMapValue for Json<LocaleMap> {
    fn to_locale_map(&self) -> LocaleMap {
        self.0.clone()
    }

    fn from_locale_map(map: LocaleMap) -> Self {
        Self(map)
    }
}

/// A nullable map column: NULL reads as an empty map, and an empty map is written as NULL.
impl<T: LocaleMapValue> LocaleMapValue for Option<T>
where
    Self: IntoExpr + Decode,
{
    fn to_locale_map(&self) -> LocaleMap {
        self.as_ref().map_or_default(T::to_locale_map)
    }

    fn from_locale_map(map: LocaleMap) -> Self {
        (!map.is_empty()).then(|| T::from_locale_map(map))
    }
}

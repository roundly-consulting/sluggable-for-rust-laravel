//! The row a slug is generated from: a create's draft, a stored model, or the model as it was
//! before an update.

use std::collections::BTreeMap;

use laravel::db::Json;
use laravel::model::{Changes, Column, Draft};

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
    fn map(&self) -> Option<LocaleMap>;
}

impl TextValue for String {
    fn text(&self) -> Option<String> {
        Some(self.clone())
    }

    fn map(&self) -> Option<LocaleMap> {
        None
    }
}

impl TextValue for Option<String> {
    fn text(&self) -> Option<String> {
        self.clone()
    }

    fn map(&self) -> Option<LocaleMap> {
        None
    }
}

impl TextValue for Json<LocaleMap> {
    fn text(&self) -> Option<String> {
        None
    }

    fn map(&self) -> Option<LocaleMap> {
        Some(self.0.clone())
    }
}

impl TextValue for Option<Json<LocaleMap>> {
    fn text(&self) -> Option<String> {
        None
    }

    fn map(&self) -> Option<LocaleMap> {
        Some(self.as_ref().map_or_else(LocaleMap::new, |map| map.0.clone()))
    }
}

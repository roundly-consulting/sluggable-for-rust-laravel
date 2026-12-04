use laravel::db::{Condition, col};
use laravel::model::Model;

use crate::SluggableError;
use crate::data::LocaleMatch;
use crate::definition::{ResolvedDefinition, SlugColumn};
use crate::locales::{SlugLocales, locale_identifier};

/// The condition a slug lookup filters on: the PHP twin's `whereSlug`, `whereSlugIn` and
/// `whereSlugInAnyLocale` scopes, as a [`Condition`] for any query of the model
/// (`Post::query().filter(condition)`). Like the scopes, it matches the slug only: add the
/// soft-delete filter yourself where the model has one.
#[derive(Debug, Clone, Copy, Default)]
pub struct WhereSlug;

impl WhereSlug {
    /// The action.
    pub const fn new() -> Self {
        Self
    }

    /// Rows whose `definition` slug is one of `slugs`, in the locales `locales` picks for a
    /// locale map.
    ///
    /// # Errors
    ///
    /// [`SluggableError::InvalidLocale`] for an invalid locale, or
    /// [`SluggableError::InvalidDefinition`] for a locale on a string slug column.
    pub fn execute<M: Model>(
        &self,
        definition: &ResolvedDefinition<M>,
        slugs: &[String],
        locale: &LocaleMatch,
        locales: &dyn SlugLocales,
    ) -> Result<Condition, SluggableError> {
        let column = definition.column_name();
        let path = |locale: &str| match definition.column {
            SlugColumn::Map(map) => Some(map.path(locale)),
            SlugColumn::NullableMap(map) => Some(map.path(locale)),
            SlugColumn::Text(_) | SlugColumn::Nullable(_) => None,
        };
        if !definition.is_localized() {
            if let LocaleMatch::Only(_) = locale {
                return Err(SluggableError::invalid(format!(
                    "The locale option [locale] applies to locale-map slugs only, but [{column}] is a string column."
                )));
            }
            return Ok(col(column).is_in(slugs.to_vec()));
        }
        let candidates = match locale {
            LocaleMatch::Only(locale) => vec![locale_identifier(locale)?],
            LocaleMatch::Chain => definition.chain(locales, None),
            LocaleMatch::Any => definition.resolvable_locales(locales, None),
        };
        Ok(candidates
            .iter()
            .filter_map(|locale| path(locale).map(|path| path.is_in(slugs.to_vec())))
            .reduce(|left, right| left | right)
            .unwrap_or_else(|| col(column).is_null() & col(column).is_not_null()))
    }
}

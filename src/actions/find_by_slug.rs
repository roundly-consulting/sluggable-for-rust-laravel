use laravel::db::{Builder, Condition};
use laravel::model::Model;
use package_toolkit_for_rust_laravel::database::query;

use crate::SluggableError;
use crate::definition::{ResolvedDefinition, SlugColumn};
use crate::locales::{SlugLocales, locale_identifier};
use crate::row::{LocaleMap, SlugRow};

/// Rows a locale-chain lookup reads before picking the best match.
const CANDIDATES: u64 = 100;

/// Finds a model by slug: the PHP twin's `whereSlug` + `orderBySlugPreference` + `findBySlug`.
#[derive(Debug, Clone, Copy, Default)]
pub struct FindBySlug;

impl FindBySlug {
    /// The action.
    pub const fn new() -> Self {
        Self
    }

    /// The model whose `definition` slug is `slug`: in `locale`, or through the locale chain
    /// (earlier locales win) when `locale` is `None`. Soft-deleted rows (a set soft-delete
    /// column) don't match.
    ///
    /// # Errors
    ///
    /// [`SluggableError::InvalidLocale`] for an invalid locale, or a failing query.
    pub async fn execute<M: Model>(
        &self,
        definition: &ResolvedDefinition<M>,
        slug: &str,
        locale: Option<&str>,
        locales: &dyn SlugLocales,
    ) -> Result<Option<M>, SluggableError> {
        let builder = live::<M>(definition);
        Ok(match definition.column.clone() {
            SlugColumn::Text(column) => builder.filter(column.eq(slug)).first().await?,
            SlugColumn::Nullable(column) => builder.filter(column.eq(slug)).first().await?,
            column => {
                let chain = match locale {
                    Some(locale) => vec![locale_identifier(locale)?],
                    None => definition.chain(locales, None),
                };
                let Some(condition) = map_condition(&column, &chain, slug) else {
                    return Ok(None);
                };
                let rows = builder.filter(condition).limit(CANDIDATES).get().await?;
                chain.iter().find_map(|locale| {
                    rows.iter()
                        .find(|row| {
                            definition
                                .column
                                .map(&SlugRow::Model(row))
                                .get(locale)
                                .is_some_and(|value| value == slug)
                        })
                        .cloned()
                })
            }
        })
    }
}

/// The rows a slug may resolve to: soft-deleted ones excluded.
pub(crate) fn live<M: Model>(definition: &ResolvedDefinition<M>) -> Builder<M> {
    let builder = query::<M>();
    match definition.trashed {
        Some(trashed) => builder.filter(trashed.is_null()),
        None => builder,
    }
}

/// `column->locale = slug` for any of the locales.
pub(crate) fn map_condition<M>(column: &SlugColumn<M>, locales: &[String], slug: &str) -> Option<Condition> {
    let path = |locale: &str| match *column {
        SlugColumn::Map(column) => Some(column.path(locale)),
        SlugColumn::NullableMap(column) => Some(column.path(locale)),
        SlugColumn::Text(_) | SlugColumn::Nullable(_) => None,
    };
    locales
        .iter()
        .filter_map(|locale| path(locale).map(|path| path.eq(slug.to_owned())))
        .reduce(|left, right| left | right)
}

/// The slug a model has now, through the locale chain for a locale map.
pub(crate) fn current_slug<M>(
    definition: &ResolvedDefinition<M>,
    model: &M,
    locales: &dyn SlugLocales,
) -> Option<String> {
    let row = SlugRow::Model(model);
    if !definition.is_localized() {
        return definition.column.text(&row);
    }
    let map: LocaleMap = definition.column.map(&row);
    definition
        .chain(locales, None)
        .iter()
        .find_map(|locale| map.get(locale).cloned())
}

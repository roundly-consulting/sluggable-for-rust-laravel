use laravel::model::Model;

use crate::definition::ResolvedDefinition;
use crate::locales::SlugLocales;
use crate::row::SlugRow;

/// Puts the models whose current-locale slug is `slug` first, then the fallback locale's: the
/// PHP twin's `orderBySlugPreference` scope, applied to rows already loaded (Laravel Rust can't
/// order by a JSON-path `CASE`). A string slug keeps the order.
#[derive(Debug, Clone, Copy, Default)]
pub struct OrderBySlugPreference;

impl OrderBySlugPreference {
    /// The action.
    pub const fn new() -> Self {
        Self
    }

    /// Sorts `models` in place (stable: equal ranks keep their order).
    pub fn execute<M: Model>(
        &self,
        definition: &ResolvedDefinition<M>,
        models: &mut [M],
        slug: &str,
        locales: &dyn SlugLocales,
    ) {
        if !definition.is_localized() {
            return;
        }
        let mut preferred = vec![locales.current()];
        preferred.extend(definition.fallback_locale_for(locales));
        preferred.dedup();
        let rank = |model: &M| {
            let map = definition.column.map(&SlugRow::Model(model));
            preferred
                .iter()
                .position(|locale| map.get(locale).is_some_and(|value| value == slug))
                .unwrap_or(preferred.len())
        };
        models.sort_by_cached_key(rank);
    }
}

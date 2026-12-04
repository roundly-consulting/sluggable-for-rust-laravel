use laravel::model::Model;

use crate::SluggableError;
use crate::definition::ResolvedDefinition;
use crate::enums::EmptySourcePolicy;
use crate::generator::{self, Seed};
use crate::locales::{SlugLocales, locale_identifier};
use crate::row::{LocaleMap, SlugRow};
use crate::slugger;

/// The unique slug a model would get now, without writing it: the PHP twin's
/// `SlugManager::generate()`.
#[derive(Debug, Clone, Copy, Default)]
pub struct GenerateSlug;

impl GenerateSlug {
    /// The action.
    pub const fn new() -> Self {
        Self
    }

    /// The slug of `definition` for `model` (`locale` for a locale map: the current one by
    /// default). A stored model doesn't collide with itself.
    ///
    /// # Errors
    ///
    /// [`SluggableError::InvalidDefinition`] for a locale on a string slug,
    /// [`SluggableError::EmptySource`] for empty sources (unless the policy is random), or a slug
    /// error.
    pub async fn execute<M: Model>(
        &self,
        definition: &ResolvedDefinition<M>,
        model: &M,
        stored: bool,
        locale: Option<&str>,
        locales: &dyn SlugLocales,
    ) -> Result<String, SluggableError> {
        let locale = if definition.is_localized() {
            Some(locale_identifier(
                &locale.map_or_else(|| locales.current(), str::to_owned),
            )?)
        } else if locale.is_some() {
            return Err(SluggableError::invalid(format!(
                "The locale option [locale] applies to locale-map slugs only, but [{}] is a string column.",
                definition.column_name()
            )));
        } else {
            None
        };
        let row = SlugRow::Model(model);
        let mut seed = Seed {
            body: generator::body(&row, definition, locale.as_deref(), locales)?,
            with_affixes: true,
        };
        if seed.body.is_empty() {
            if definition.empty_source != EmptySourcePolicy::Random {
                return Err(SluggableError::EmptySource {
                    model: M::META.morph.to_owned(),
                    column: definition.column_name().to_owned(),
                    locale,
                });
            }
            seed.body = slugger::random(definition.random_length, definition.format.lowercase);
        }
        let ignore = stored.then(|| M::META.key.get(model).clone());
        let probe = generator::probe(row, ignore, definition, locale.as_deref(), &LocaleMap::new(), locales);
        generator::unique(&probe, definition, locale.as_deref(), &seed).await
    }
}

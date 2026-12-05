use std::future::Future;
use std::marker::PhantomData;
use std::sync::Arc;

use laravel::db::Condition;
use laravel::model::{KeySource, Model, ModelKey};
use package_toolkit_for_rust_laravel::{app, async_trait, reference};

use crate::actions::{
    EnsureSlugIndexes, FindBySlug, FindDuplicateSlugs, GenerateSlug, GenerateSlugs, OrderBySlugPreference,
    PruneSlugHistory, QueueSlugRegeneration, RegenerateSlugs, ResolveSlugFromHistory, WhereSlug,
};
use crate::data::{
    GenerateSlugsRequest, GenerationTrigger, LocaleMatch, RegenerateSlugsData, RegenerationReport, SlugChange,
    SlugDuplicate,
};
use crate::definition::ResolvedDefinition;
use crate::indexes::SlugIndexReport;
use crate::lifecycle::{self, Sluggable};
use crate::locales::SlugLocales;
use crate::row::{LocaleMap, SlugRow};
use crate::slugger::{self, SlugFormat};
use crate::{SluggableApi, SluggableError, state};

/// The package's API: thin methods that run an action each. Resolve it as
/// `dyn SluggableApi` (the [`sluggable()`](crate::sluggable) helper), or use it directly for the
/// generic, model-scoped methods.
#[derive(Debug, Clone, Copy, Default)]
pub struct SluggableManager;

impl SluggableManager {
    /// The model-scoped API for `M`.
    pub const fn model<M: Sluggable>(&self) -> ModelSlugs<M> {
        ModelSlugs::new()
    }

    /// Runs `future` without slug generation (seeding, imports).
    pub async fn without_generation<F: Future>(&self, future: F) -> F::Output {
        state::without_generation(future).await
    }

    /// Runs `future` with every slug lock lifted.
    pub async fn unlocked<F: Future>(&self, future: F) -> F::Output {
        state::unlocked(future).await
    }
}

#[async_trait]
impl SluggableApi for SluggableManager {
    fn slugify(&self, text: &str, language: Option<&str>, separator: Option<&str>) -> Result<String, SluggableError> {
        let config = lifecycle::config();
        let separator = separator.unwrap_or(&config.separator);
        if !crate::support::pattern(r"\A[-._~]{1,3}\z").is_match(separator) {
            return Err(SluggableError::invalid(format!(
                "The slug separator must be 1-3 characters of [-._~], [{separator}] given."
            )));
        }
        let format = SlugFormat {
            separator: separator.to_owned(),
            max_length: usize::try_from(config.max_length.get()).unwrap_or(usize::MAX),
            max_words: config
                .max_words
                .map(|words| usize::try_from(words.get()).unwrap_or(usize::MAX)),
            dictionary: config.dictionary_pairs(),
            lowercase: config.lowercase,
            unicode: config.unicode,
            max_source_length: usize::try_from(config.max_source_length.get()).unwrap_or(usize::MAX),
            ..SlugFormat::default()
        };
        slugger::slugify(text, &format, Some(language.unwrap_or(&config.language)), None)
    }

    async fn locales(&self) -> Arc<dyn SlugLocales> {
        lifecycle::locales().await
    }

    fn is_generation_enabled(&self) -> bool {
        state::is_generation_enabled()
    }

    fn is_unlocked(&self) -> bool {
        state::is_unlocked()
    }

    async fn prune_history(&self) -> Result<u64, SluggableError> {
        running("SluggableManager::prune_history()")?;
        let days = lifecycle::config()
            .prune_after_days
            .map(|days| u32::try_from(days.get()).unwrap_or(u32::MAX));
        PruneSlugHistory::new().execute(days).await
    }
}

/// The API for one sluggable model type: lookups, generation and maintenance.
pub struct ModelSlugs<M> {
    model: PhantomData<fn() -> M>,
}

impl<M> std::fmt::Debug for ModelSlugs<M> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ModelSlugs")
    }
}

impl<M: Sluggable> Default for ModelSlugs<M> {
    fn default() -> Self {
        Self::new()
    }
}

impl<M: Sluggable> ModelSlugs<M> {
    /// The handle.
    pub const fn new() -> Self {
        Self { model: PhantomData }
    }

    /// The model's resolved definitions.
    ///
    /// # Errors
    ///
    /// [`SluggableError::InvalidDefinition`] for an invalid definition.
    pub fn options(&self) -> Result<Vec<ResolvedDefinition<M>>, SluggableError> {
        lifecycle::definitions::<M>()
    }

    /// The definition of `column`, or the route-key (else first) one.
    ///
    /// # Errors
    ///
    /// [`SluggableError::InvalidDefinition`] for an unknown column or an invalid definition.
    pub fn definition(&self, column: Option<&str>) -> Result<ResolvedDefinition<M>, SluggableError> {
        let mut definitions = self.options()?;
        let index = match column {
            Some(column) => definitions
                .iter()
                .position(|definition| definition.column_name() == column),
            None => definitions
                .iter()
                .position(|definition| definition.route_key)
                .or_else(|| (!definitions.is_empty()).then_some(0)),
        };
        match index {
            Some(index) => Ok(definitions.swap_remove(index)),
            None => Err(SluggableError::invalid(format!(
                "[{}] has no slug definition for [{}].",
                M::META.morph,
                column.unwrap_or("?")
            ))),
        }
    }

    /// The model whose slug (of `column`, default: the route-key column) is `slug`, in `locale`
    /// or through the locale chain.
    ///
    /// # Errors
    ///
    /// An invalid definition or locale, or a failing query.
    pub async fn find_by_slug(
        &self,
        slug: &str,
        column: Option<&str>,
        locale: Option<&str>,
    ) -> Result<Option<M>, SluggableError> {
        running("ModelSlugs::find_by_slug()")?;
        let definition = self.definition(column)?;
        let locales = lifecycle::locales().await;
        FindBySlug::new()
            .execute(&definition, slug, locale, locales.as_ref())
            .await
    }

    /// Like [`find_by_slug`](Self::find_by_slug), or [`SluggableError::NotFound`].
    ///
    /// # Errors
    ///
    /// [`SluggableError::NotFound`], or what `find_by_slug` returns.
    pub async fn find_by_slug_or_fail(
        &self,
        slug: &str,
        column: Option<&str>,
        locale: Option<&str>,
    ) -> Result<M, SluggableError> {
        self.find_by_slug(slug, column, locale)
            .await?
            .ok_or_else(|| SluggableError::NotFound {
                model: M::META.morph.to_owned(),
                slug: slug.to_owned(),
            })
    }

    /// The condition matching rows whose slug (of `column`, default: the route-key column) is
    /// `slug`: in `locale`, or through the locale chain. The PHP twin's `whereSlug` scope; filter
    /// any query with it (`Post::query().filter(..)`).
    ///
    /// # Errors
    ///
    /// An invalid definition or locale, or a locale on a string slug column.
    pub async fn where_slug(
        &self,
        slug: &str,
        column: Option<&str>,
        locale: Option<&str>,
    ) -> Result<Condition, SluggableError> {
        self.where_slug_in([slug], column, locale).await
    }

    /// Like [`where_slug`](Self::where_slug), for any of `slugs` (`whereSlugIn`).
    ///
    /// # Errors
    ///
    /// An invalid definition or locale, or a locale on a string slug column.
    pub async fn where_slug_in(
        &self,
        slugs: impl IntoIterator<Item = impl Into<String>>,
        column: Option<&str>,
        locale: Option<&str>,
    ) -> Result<Condition, SluggableError> {
        let definition = self.definition(column)?;
        let locales = lifecycle::locales().await;
        let slugs: Vec<String> = slugs.into_iter().map(Into::into).collect();
        let locale = locale.map_or(LocaleMatch::Chain, |locale| LocaleMatch::Only(locale.to_owned()));
        WhereSlug::new().execute(&definition, &slugs, &locale, locales.as_ref())
    }

    /// The condition matching rows whose slug is `slug` in any locale a lookup may resolve
    /// (`whereSlugInAnyLocale`).
    ///
    /// # Errors
    ///
    /// An invalid definition.
    pub async fn where_slug_in_any_locale(
        &self,
        slug: &str,
        column: Option<&str>,
    ) -> Result<Condition, SluggableError> {
        let definition = self.definition(column)?;
        let locales = lifecycle::locales().await;
        WhereSlug::new().execute(&definition, &[slug.to_owned()], &LocaleMatch::Any, locales.as_ref())
    }

    /// Sorts loaded `models` so the one whose current-locale slug is `slug` comes first, then the
    /// fallback locale's (`orderBySlugPreference`, applied in memory).
    ///
    /// # Errors
    ///
    /// An invalid definition.
    pub async fn order_by_slug_preference(
        &self,
        models: &mut [M],
        slug: &str,
        column: Option<&str>,
    ) -> Result<(), SluggableError> {
        let definition = self.definition(column)?;
        let locales = lifecycle::locales().await;
        OrderBySlugPreference::new().execute(&definition, models, slug, locales.as_ref());
        Ok(())
    }

    /// The model that used to have `slug` (and isn't soft-deleted), newest entry first.
    ///
    /// # Errors
    ///
    /// An invalid definition, or a failing query.
    pub async fn find_in_history(
        &self,
        slug: &str,
        column: Option<&str>,
        locale: Option<&str>,
    ) -> Result<Option<M>, SluggableError> {
        running("ModelSlugs::find_in_history()")?;
        let definition = self.definition(column)?;
        ResolveSlugFromHistory::new().execute(&definition, slug, locale).await
    }

    /// The model a route segment names: by slug, then by key (with `bind_by_key_fallback` and a
    /// key-shaped value), then through the history (with `redirect_from_history`):
    /// [`SluggableError::Moved`], which renders as a redirect to the current slug.
    ///
    /// # Errors
    ///
    /// [`SluggableError::NotFound`], [`SluggableError::Moved`], or a failing query.
    pub async fn resolve_route(&self, value: &str) -> Result<M, SluggableError> {
        running("ModelSlugs::resolve_route()")?;
        let definition = self.definition(None)?;
        let not_found = || SluggableError::NotFound {
            model: M::META.morph.to_owned(),
            slug: value.to_owned(),
        };
        if !is_bindable(value, &definition) {
            return Err(not_found());
        }
        let locales = lifecycle::locales().await;
        if let Some(found) = FindBySlug::new()
            .execute(&definition, value, None, locales.as_ref())
            .await?
        {
            return Ok(found);
        }
        if definition.key_fallback
            && let Some(key) = key_shaped::<M>(value)
            && let Some(found) = crate::actions::live::<M>(&definition)
                .filter(M::META.key.eq(key))
                .first()
                .await?
        {
            return Ok(found);
        }
        if !definition.redirect_from_history {
            return Err(not_found());
        }
        let Some(target) = ResolveSlugFromHistory::new().execute(&definition, value, None).await? else {
            return Err(not_found());
        };
        match crate::actions::current_slug(&definition, &target, locales.as_ref()) {
            Some(current) if current != value => Err(SluggableError::Moved {
                model: M::META.morph.to_owned(),
                requested: value.to_owned(),
                current,
                status: lifecycle::config().redirect_status.code(),
            }),
            _ => Err(not_found()),
        }
    }

    /// The slug `model` holds now (of `column`, default: the route-key column), through the
    /// locale chain for a locale map.
    ///
    /// # Errors
    ///
    /// An invalid definition.
    pub async fn current_slug(&self, model: &M, column: Option<&str>) -> Result<Option<String>, SluggableError> {
        let definition = self.definition(column)?;
        let locales = lifecycle::locales().await;
        Ok(crate::actions::current_slug(&definition, model, locales.as_ref()))
    }

    /// The locale map of a locale-map slug column (empty for a string column).
    ///
    /// # Errors
    ///
    /// An invalid definition.
    pub fn slug_map(&self, model: &M, column: Option<&str>) -> Result<LocaleMap, SluggableError> {
        let definition = self.definition(column)?;
        Ok(definition.column.map(&SlugRow::Model(model)))
    }

    /// The unique slug `model` would get now, without writing it (`stored`: the model is in the
    /// database, so it doesn't collide with itself).
    ///
    /// # Errors
    ///
    /// [`SluggableError::EmptySource`], an invalid definition or locale, or a slug error.
    pub async fn generate(
        &self,
        model: &M,
        stored: bool,
        column: Option<&str>,
        locale: Option<&str>,
    ) -> Result<String, SluggableError> {
        running("ModelSlugs::generate()")?;
        let definition = self.definition(column)?;
        let locales = lifecycle::locales().await;
        GenerateSlug::new()
            .execute(&definition, model, stored, locale, locales.as_ref())
            .await
    }

    /// Recomputes `model`'s slugs in memory (as a manual regeneration) without saving.
    ///
    /// # Errors
    ///
    /// A slug error.
    pub async fn recompute(
        &self,
        model: &mut M,
        columns: Option<Vec<String>>,
        locales_filter: Option<Vec<String>>,
    ) -> Result<Vec<SlugChange>, SluggableError> {
        running("ModelSlugs::recompute()")?;
        let definitions = self.options()?;
        let locales = lifecycle::locales().await;
        let generation = GenerateSlugs::new()
            .execute(
                &definitions,
                &GenerateSlugsRequest {
                    row: SlugRow::Model(model),
                    key: Some(M::META.key.get(model).clone()),
                    changes: None,
                    trigger: GenerationTrigger::Manual,
                    mode: None,
                    force: false,
                    columns,
                    locales: locales_filter,
                },
                locales.as_ref(),
            )
            .await?;
        lifecycle::apply(model, &definitions, generation.writes);
        Ok(generation.changes)
    }

    /// Regenerates `model`'s slugs and saves it.
    ///
    /// # Errors
    ///
    /// A slug error, or a failing write.
    pub async fn regenerate_model(
        &self,
        model: &mut M,
        columns: Option<Vec<String>>,
        locales: Option<Vec<String>>,
    ) -> Result<Vec<SlugChange>, SluggableError> {
        running("ModelSlugs::regenerate_model()")?;
        RegenerateSlugs::new().one(model, columns, locales).await
    }

    /// Backfills or regenerates the slugs of every row.
    ///
    /// # Errors
    ///
    /// A slug error, or a failing query.
    pub async fn regenerate(&self, data: &RegenerateSlugsData) -> Result<RegenerationReport, SluggableError> {
        running("ModelSlugs::regenerate()")?;
        RegenerateSlugs::new().execute::<M>(data).await
    }

    /// Queues the regeneration as one job per chunk and returns how many.
    ///
    /// # Errors
    ///
    /// A failing query or dispatch.
    pub async fn queue_regeneration(&self, data: &RegenerateSlugsData) -> Result<usize, SluggableError> {
        running("ModelSlugs::queue_regeneration()")?;
        QueueSlugRegeneration::new().execute::<M>(data).await
    }

    /// The slugs a unique index would reject.
    ///
    /// # Errors
    ///
    /// An invalid definition or locale, or a failing query.
    pub async fn duplicates(
        &self,
        column: Option<&str>,
        locale: Option<&str>,
    ) -> Result<Vec<SlugDuplicate>, SluggableError> {
        running("ModelSlugs::duplicates()")?;
        FindDuplicateSlugs::new()
            .execute(&self.options()?, column, locale)
            .await
    }

    /// Creates (or, with `dry_run`, lists) the unique indexes the definitions need.
    ///
    /// # Errors
    ///
    /// An unsupported driver, an invalid identifier, or a failing statement.
    pub async fn indexes(&self, dry_run: bool, columns: Option<&[String]>) -> Result<SlugIndexReport, SluggableError> {
        running("ModelSlugs::indexes()")?;
        let locales = lifecycle::locales().await;
        EnsureSlugIndexes::new()
            .execute(&self.options()?, columns, locales.as_ref(), dry_run)
            .await
    }
}

/// `Ok` inside a running application: the database methods return an error, not a panic, outside one.
fn running(what: &str) -> Result<(), SluggableError> {
    app::ensure_running(what).map_err(SluggableError::from)
}

/// Whether a route value may be a slug: non-empty, within `max_length`, no control characters.
fn is_bindable<M>(value: &str, definition: &ResolvedDefinition<M>) -> bool {
    !value.is_empty() && value.chars().count() <= definition.format.max_length && !value.chars().any(char::is_control)
}

/// The key a route value names, when it is shaped like `M`'s key: at most 18 digits for an
/// integer key, a valid uuid/ulid for a generated one, never for a plain string key (the PHP
/// twin's `sluggableIsKeyShaped`). The key binds with its own type, so PostgreSQL never compares
/// a uuid column with a number.
fn key_shaped<M: Model>(value: &str) -> Option<M::Key> {
    match M::Key::source() {
        KeySource::Database => (value.len() <= 18)
            .then(|| reference::parse_int_key(value))
            .flatten()
            .and_then(|number| serde_json::from_value(serde_json::Value::from(number)).ok()),
        KeySource::Generated(_) => serde_json::from_value(serde_json::Value::String(value.to_owned())).ok(),
        KeySource::Input => None,
    }
}

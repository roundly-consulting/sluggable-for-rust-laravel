//! How a model's slug is made: the PHP twin's `SlugDefinition` / `SlugOptions`, over typed
//! columns.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock};

use laravel::db::{Builder, Condition, Decode, Expr, IntoExpr};
use laravel::model::{Changes, Column, Draft, Model, UpdateBuilder};
use laravel::time::Timestamp;
use regex::Regex;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::SluggableError;
use crate::config::SluggableConfig;
use crate::enums::{
    EmptySourcePolicy, LocaleFallback, LocaleUniqueness, ManualSlugPolicy, SuffixStrategy, TargetLocales, Uniqueness,
    UpdatePolicy,
};
use crate::locales::{SlugLocales, is_locale};
use crate::row::{LocaleMap, LocaleMapValue, SlugRow, TextValue};
use crate::slugger::{CustomSlugger, SlugFormat};
use crate::support::pattern;

static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A[-._~]{1,3}\z"));

/// A closure over the row being slugged and the locale (`None` for a string slug).
pub type RowFn<M, T> = Arc<dyn Fn(&SlugRow<'_, M>, Option<&str>) -> T + Send + Sync>;

/// A closure over the row being slugged.
pub type RowCheck<M> = Arc<dyn Fn(&SlugRow<'_, M>) -> bool + Send + Sync>;

/// A custom collision suffix: `(base, attempt) -> suffix`, attempt counting from the start.
pub type SuffixFn = Arc<dyn Fn(&str, u32) -> String + Send + Sync>;

/// Computes a transliteration language from a locale.
pub type LanguageFn = Arc<dyn Fn(Option<&str>) -> Option<String> + Send + Sync>;

/// Computes the target locales of a row.
pub type LocalesFn<M> = Arc<dyn Fn(&SlugRow<'_, M>) -> Vec<String> + Send + Sync>;

/// Computes a uniqueness scope from a row.
pub type ScopeFn<M> = Arc<dyn Fn(&SlugRow<'_, M>) -> Condition + Send + Sync>;

/// The column a slug is stored in.
pub enum SlugColumn<M> {
    /// A `NOT NULL` string column.
    Text(Column<M, String>),
    /// A nullable string column.
    Nullable(Column<M, Option<String>>),
    /// A JSON locale map (`{"en": "hello", "sk": "ahoj"}`): `Json<LocaleMap>`, its `Option`, or
    /// any other [`LocaleMapValue`] column.
    Map(MapColumn<M>),
}

impl<M> Clone for SlugColumn<M> {
    fn clone(&self) -> Self {
        match self {
            Self::Text(column) => Self::Text(*column),
            Self::Nullable(column) => Self::Nullable(*column),
            Self::Map(column) => Self::Map(column.clone()),
        }
    }
}

impl<M> SlugColumn<M> {
    /// The column's name.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Text(column) => column.name(),
            Self::Nullable(column) => column.name(),
            Self::Map(column) => column.name(),
        }
    }

    /// Whether the column is a locale map.
    pub const fn is_map(&self) -> bool {
        matches!(self, Self::Map(_))
    }

    /// The row's string slug (blank reads as none).
    pub(crate) fn text(&self, row: &SlugRow<'_, M>) -> Option<String> {
        let value = match self {
            Self::Text(column) => row.get(*column).and_then(TextValue::text),
            Self::Nullable(column) => row.get(*column).and_then(TextValue::text),
            Self::Map(_) => None,
        };
        value.filter(|value| !crate::slugger::php_trim(value).is_empty())
    }

    /// The row's locale map (empty when unset).
    pub(crate) fn map(&self, row: &SlugRow<'_, M>) -> LocaleMap {
        match self {
            Self::Map(column) => column.read(row),
            Self::Text(_) | Self::Nullable(_) => None,
        }
        .unwrap_or_default()
    }
}

/// Converts a typed column into a [`SlugColumn`].
pub trait IntoSlugColumn<M> {
    /// The slug column.
    fn into_slug_column(self) -> SlugColumn<M>;
}

impl<M> IntoSlugColumn<M> for Column<M, String> {
    fn into_slug_column(self) -> SlugColumn<M> {
        SlugColumn::Text(self)
    }
}

impl<M> IntoSlugColumn<M> for Column<M, Option<String>> {
    fn into_slug_column(self) -> SlugColumn<M> {
        SlugColumn::Nullable(self)
    }
}

impl<M: 'static, T: LocaleMapValue> IntoSlugColumn<M> for Column<M, T> {
    fn into_slug_column(self) -> SlugColumn<M> {
        SlugColumn::Map(MapColumn {
            access: Arc::new(TypedMap(self)),
        })
    }
}

/// A locale-map slug column, whatever [`LocaleMapValue`] type stores it.
pub struct MapColumn<M> {
    access: Arc<dyn MapAccess<M>>,
}

impl<M> Clone for MapColumn<M> {
    fn clone(&self) -> Self {
        Self {
            access: Arc::clone(&self.access),
        }
    }
}

impl<M> MapColumn<M> {
    /// The column's name.
    pub fn name(&self) -> &'static str {
        self.access.name()
    }

    /// The JSON path of `locale` inside the column, qualified with the model's table.
    pub fn path(&self, locale: &str) -> Expr {
        self.access.path(locale)
    }

    /// The row's map, or `None` when a draft doesn't set the column.
    pub(crate) fn read(&self, row: &SlugRow<'_, M>) -> Option<LocaleMap> {
        self.access.read(row)
    }

    /// Writes `map` onto the model in memory.
    pub(crate) fn write(&self, model: &mut M, map: LocaleMap) {
        self.access.write(model, map);
    }

    /// Sets `map` on a create's draft.
    pub(crate) fn draft(&self, draft: &mut Draft<M>, map: LocaleMap) {
        self.access.draft(draft, map);
    }
}

impl<M: Model> MapColumn<M> {
    /// Adds `map` to an update.
    pub(crate) fn update<'a>(&self, builder: UpdateBuilder<'a, M>, map: LocaleMap) -> UpdateBuilder<'a, M> {
        self.access.update(builder, map)
    }

    /// The maps of the rows `builder` matches.
    pub(crate) async fn pluck(&self, builder: Builder<M>) -> laravel::Result<Vec<LocaleMap>> {
        self.access.pluck(builder).await
    }
}

type Maps = Pin<Box<dyn Future<Output = laravel::Result<Vec<LocaleMap>>> + Send>>;

/// The typed operations of a map column, behind one object-safe trait.
trait MapAccess<M>: Send + Sync {
    fn name(&self) -> &'static str;
    fn path(&self, locale: &str) -> Expr;
    fn read(&self, row: &SlugRow<'_, M>) -> Option<LocaleMap>;
    fn write(&self, model: &mut M, map: LocaleMap);
    fn draft(&self, draft: &mut Draft<M>, map: LocaleMap);
    fn update<'a>(&self, builder: UpdateBuilder<'a, M>, map: LocaleMap) -> UpdateBuilder<'a, M>
    where
        M: Model;
    fn pluck(&self, builder: Builder<M>) -> Maps
    where
        M: Model;
}

struct TypedMap<M, T>(Column<M, T>);

impl<M: 'static, T: LocaleMapValue> MapAccess<M> for TypedMap<M, T> {
    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn path(&self, locale: &str) -> Expr {
        self.0.path(locale)
    }

    fn read(&self, row: &SlugRow<'_, M>) -> Option<LocaleMap> {
        row.get(self.0).map(T::to_locale_map)
    }

    fn write(&self, model: &mut M, map: LocaleMap) {
        // `Column::__get_mut` is the framework's (hidden) field accessor; it is the only way to
        // set a column of a generic model.
        *self.0.__get_mut(model) = T::from_locale_map(map);
    }

    fn draft(&self, draft: &mut Draft<M>, map: LocaleMap) {
        draft.set(self.0, T::from_locale_map(map));
    }

    fn update<'a>(&self, builder: UpdateBuilder<'a, M>, map: LocaleMap) -> UpdateBuilder<'a, M>
    where
        M: Model,
    {
        builder.set(self.0, T::from_locale_map(map))
    }

    fn pluck(&self, builder: Builder<M>) -> Maps
    where
        M: Model,
    {
        let plucked = builder.pluck(self.0);
        Box::pin(async move { Ok(plucked.await?.iter().map(T::to_locale_map).collect()) })
    }
}

/// What a source reads from the row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceValue {
    /// Plain text (`None` when empty or unset).
    Text(Option<String>),
    /// A locale map.
    Map(LocaleMap),
}

/// One part of a slug's source text.
pub struct Source<M> {
    pub(crate) column: Option<&'static str>,
    pub(crate) read: RowFn<M, SourceValue>,
}

impl<M> Clone for Source<M> {
    fn clone(&self) -> Self {
        Self {
            column: self.column,
            read: self.read.clone(),
        }
    }
}

impl<M: 'static> Source<M> {
    /// A source computed from the row and the locale being generated (`None` for a string slug),
    /// like the PHP twin's closure sources and dot-path relation sources.
    pub fn computed(read: impl Fn(&SlugRow<'_, M>, Option<&str>) -> String + Send + Sync + 'static) -> Self {
        Self {
            column: None,
            read: Arc::new(move |row, locale| SourceValue::Text(Some(read(row, locale)))),
        }
    }
}

/// Converts a typed column (text, optional text, number or locale map) or a [`Source`] into a
/// slug source.
pub trait IntoSource<M> {
    /// The source.
    fn into_source(self) -> Source<M>;
}

impl<M> IntoSource<M> for Source<M> {
    fn into_source(self) -> Source<M> {
        self
    }
}

macro_rules! text_sources {
    ($($type:ty => $read:expr),* $(,)?) => { $(
        impl<M: 'static> IntoSource<M> for Column<M, $type> {
            fn into_source(self) -> Source<M> {
                Source {
                    column: Some(self.name()),
                    read: Arc::new(move |row, _| SourceValue::Text(row.get(self).and_then($read))),
                }
            }
        }
    )* };
}

text_sources! {
    String => |value: &String| Some(value.clone()),
    Option<String> => |value: &Option<String>| value.clone(),
    i64 => |value: &i64| Some(value.to_string()),
    Option<i64> => |value: &Option<i64>| value.map(|value| value.to_string()),
    i32 => |value: &i32| Some(value.to_string()),
    Option<i32> => |value: &Option<i32>| value.map(|value| value.to_string()),
}

impl<M: 'static, T: LocaleMapValue> IntoSource<M> for Column<M, T> {
    fn into_source(self) -> Source<M> {
        Source {
            column: Some(self.name()),
            read: Arc::new(move |row, _| SourceValue::Map(row.get(self).map_or_default(T::to_locale_map))),
        }
    }
}

/// A scope column: slugs are unique among rows with the same value.
#[doc(hidden)]
pub trait ScopePart<M>: Send + Sync {
    /// The column's name.
    fn name(&self) -> &'static str;
    /// The condition matching the row's scope.
    fn condition(&self, row: &SlugRow<'_, M>) -> Condition;
    /// Whether the update changes the column.
    fn changed(&self, changes: &Changes<M>) -> bool;
    /// The model's value, for reports: as JSON, so `None` reads `null` and a number a number.
    fn describe(&self, model: &M) -> serde_json::Value;
    /// The condition matching `value` (from a rule or a request), bound with the column's own
    /// type: text input is read as the number an integer column holds, so PostgreSQL never
    /// compares a `bigint` column with text. `None` when `value` can't be the column's.
    fn condition_for(&self, value: &serde_json::Value) -> Option<Condition>;
}

struct ScopeColumn<M, T>(Column<M, T>);

impl<M, T> ScopePart<M> for ScopeColumn<M, T>
where
    M: Send + Sync,
    T: IntoExpr + Clone + Decode + PartialEq + std::fmt::Debug + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn condition(&self, row: &SlugRow<'_, M>) -> Condition {
        match row.get(self.0) {
            Some(value) => self.0.eq(value.clone()),
            // A create that doesn't set a column that can't be NULL (`#[default]`) stores the
            // database default, which the probe can't know: it doesn't constrain on the column,
            // so it never misses a collision.
            None if row.is_draft() && serde_json::from_value::<T>(serde_json::Value::Null).is_err() => {
                laravel::db::all(std::iter::empty::<Option<Condition>>())
            }
            None => laravel::db::col(self.0.name()).is_null(),
        }
    }

    fn changed(&self, changes: &Changes<M>) -> bool {
        changes.has(self.0)
    }

    fn describe(&self, model: &M) -> serde_json::Value {
        serde_json::to_value(self.0.get(model)).unwrap_or(serde_json::Value::Null)
    }

    fn condition_for(&self, value: &serde_json::Value) -> Option<Condition> {
        if value.is_null() {
            return Some(laravel::db::col(self.0.name()).is_null());
        }
        let decoded = serde_json::from_value::<T>(value.clone())
            .ok()
            .or_else(|| match value {
                serde_json::Value::String(text) => serde_json::from_str::<T>(text.trim()).ok(),
                serde_json::Value::Number(number) => {
                    serde_json::from_value::<T>(serde_json::Value::String(number.to_string())).ok()
                }
                _ => None,
            })?;
        Some(self.0.eq(decoded))
    }
}

/// Converts a typed column into a scope column.
pub trait IntoScope<M> {
    /// The scope column.
    #[doc(hidden)]
    fn into_scope(self) -> Arc<dyn ScopePart<M>>;
}

impl<M, T> IntoScope<M> for Column<M, T>
where
    M: Send + Sync + 'static,
    T: IntoExpr + Clone + Decode + PartialEq + std::fmt::Debug + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    fn into_scope(self) -> Arc<dyn ScopePart<M>> {
        Arc::new(ScopeColumn(self))
    }
}

/// How a definition picks its transliteration language.
#[derive(Clone)]
enum Language {
    Default,
    Fixed(Option<String>),
    Computed(LanguageFn),
}

/// An affix: fixed text or computed from the row.
#[derive(Clone)]
enum Affix<M> {
    Fixed(String),
    Computed(RowFn<M, String>),
}

/// Which locales a locale-map slug is generated for.
#[derive(Clone)]
pub(crate) enum Targets<M> {
    Policy(TargetLocales),
    Fixed(Vec<String>),
    Computed(LocalesFn<M>),
}

/// The definition of one slug column, built fluently:
///
/// ```ignore
/// SlugDefinition::new(Post::slug).from(Post::title).unique_within(Post::team_id).keep_history(true)
/// ```
///
/// Unset options take the [`SluggableConfig`] defaults when the definition is resolved.
// `Option<Option<_>>`: `None` takes the config default, `Some(None)` turns the option off.
#[allow(clippy::option_option)]
pub struct SlugDefinition<M> {
    column: SlugColumn<M>,
    sources: Vec<Source<M>>,
    source_locale: Option<String>,
    separator: Option<String>,
    max_length: Option<usize>,
    max_words: Option<Option<usize>>,
    language: Language,
    dictionary: Option<Vec<(String, String)>>,
    unicode: Option<bool>,
    lowercase: Option<bool>,
    slugger: Option<CustomSlugger>,
    reserved: Vec<String>,
    prefix: Option<Affix<M>>,
    suffix: Option<Affix<M>>,
    uniqueness: Option<Uniqueness>,
    scope_columns: Vec<Arc<dyn ScopePart<M>>>,
    scope: Option<ScopeFn<M>>,
    locale_uniqueness: Option<LocaleUniqueness>,
    include_trashed: Option<bool>,
    trashed: Option<Column<M, Option<Timestamp>>>,
    suffix_strategy: Option<SuffixStrategy>,
    suffix_start: Option<u32>,
    random_length: Option<usize>,
    suffix_generator: Option<SuffixFn>,
    on_create: Option<bool>,
    on_update: Option<UpdatePolicy>,
    manual: Option<ManualSlugPolicy>,
    empty_source: Option<EmptySourcePolicy>,
    lock_when: Option<RowCheck<M>>,
    locked: bool,
    skip_when: Option<RowCheck<M>>,
    locales: Option<Targets<M>>,
    fallback: Option<LocaleFallback>,
    fallback_locale: Option<Option<String>>,
    route_key: bool,
    key_fallback: Option<bool>,
    keep_history: Option<bool>,
    redirect_from_history: Option<bool>,
    avoid_historical: Option<bool>,
    retries: Option<u32>,
}

impl<M: Model> SlugDefinition<M> {
    /// A definition for `column`: a `String`, `Option<String>` or `Json<LocaleMap>` column.
    pub fn new(column: impl IntoSlugColumn<M>) -> Self {
        Self {
            column: column.into_slug_column(),
            sources: Vec::new(),
            source_locale: None,
            separator: None,
            max_length: None,
            max_words: None,
            language: Language::Default,
            dictionary: None,
            unicode: None,
            lowercase: None,
            slugger: None,
            reserved: Vec::new(),
            prefix: None,
            suffix: None,
            uniqueness: None,
            scope_columns: Vec::new(),
            scope: None,
            locale_uniqueness: None,
            include_trashed: None,
            trashed: None,
            suffix_strategy: None,
            suffix_start: None,
            random_length: None,
            suffix_generator: None,
            on_create: None,
            on_update: None,
            manual: None,
            empty_source: None,
            lock_when: None,
            locked: false,
            skip_when: None,
            locales: None,
            fallback: None,
            fallback_locale: None,
            route_key: false,
            key_fallback: None,
            keep_history: None,
            redirect_from_history: None,
            avoid_historical: None,
            retries: None,
        }
    }

    /// The slug column's name.
    pub fn column_name(&self) -> &'static str {
        self.column.name()
    }

    /// Adds a source: a column, or a [`Source::computed`] closure. Several sources join with a
    /// space.
    #[must_use]
    pub fn from(mut self, source: impl IntoSource<M>) -> Self {
        self.sources.push(source.into_source());
        self
    }

    /// The locale a locale-map source is read in for a string slug.
    #[must_use]
    pub fn source_locale(mut self, locale: impl Into<String>) -> Self {
        self.source_locale = Some(locale.into());
        self
    }

    /// The word separator: 1–3 of `-`, `.`, `_`, `~`.
    #[must_use]
    pub fn separator(mut self, separator: impl Into<String>) -> Self {
        self.separator = Some(separator.into());
        self
    }

    /// The longest slug, in characters (8–2048).
    #[must_use]
    pub const fn max_length(mut self, chars: usize) -> Self {
        self.max_length = Some(chars);
        self
    }

    /// The most words a slug keeps, or `None` for no limit.
    #[must_use]
    pub const fn max_words(mut self, words: Option<usize>) -> Self {
        self.max_words = Some(words);
        self
    }

    /// The transliteration language (`de` reads `ü` as `ue`); `None` uses the locale.
    #[must_use]
    pub fn language(mut self, language: Option<&str>) -> Self {
        self.language = Language::Fixed(language.map(str::to_owned));
        self
    }

    /// The transliteration language per locale.
    #[must_use]
    pub fn language_using(mut self, language: impl Fn(Option<&str>) -> Option<String> + Send + Sync + 'static) -> Self {
        self.language = Language::Computed(Arc::new(language));
        self
    }

    /// Replacements applied before slugging, in order.
    #[must_use]
    pub fn dictionary<K: Into<String>, V: Into<String>>(mut self, map: impl IntoIterator<Item = (K, V)>) -> Self {
        self.dictionary = Some(map.into_iter().map(|(key, value)| (key.into(), value.into())).collect());
        self
    }

    /// Keep Unicode letters instead of transliterating.
    #[must_use]
    pub const fn unicode(mut self, on: bool) -> Self {
        self.unicode = Some(on);
        self
    }

    /// Lowercase the slug.
    #[must_use]
    pub const fn lowercase(mut self, on: bool) -> Self {
        self.lowercase = Some(on);
        self
    }

    /// A slugger that replaces the pipeline: `(cleaned source, locale) -> slug`. Its output must
    /// be letters, digits and the separator.
    #[must_use]
    pub fn using(mut self, slugger: impl Fn(&str, Option<&str>) -> String + Send + Sync + 'static) -> Self {
        self.slugger = Some(Arc::new(slugger));
        self
    }

    /// Words this slug may not be (on top of the configured ones).
    #[must_use]
    pub fn reserved<S: Into<String>>(mut self, words: impl IntoIterator<Item = S>) -> Self {
        self.reserved
            .extend(words.into_iter().map(|word| word.into().to_lowercase()));
        self
    }

    /// A fixed prefix, slugged.
    #[must_use]
    pub fn prefix(mut self, prefix: impl Into<String>) -> Self {
        self.prefix = Some(Affix::Fixed(prefix.into()));
        self
    }

    /// A prefix computed from the row and locale, slugged.
    #[must_use]
    pub fn prefix_using(
        mut self,
        prefix: impl Fn(&SlugRow<'_, M>, Option<&str>) -> String + Send + Sync + 'static,
    ) -> Self {
        self.prefix = Some(Affix::Computed(Arc::new(prefix)));
        self
    }

    /// A fixed suffix, slugged.
    #[must_use]
    pub fn suffix(mut self, suffix: impl Into<String>) -> Self {
        self.suffix = Some(Affix::Fixed(suffix.into()));
        self
    }

    /// A suffix computed from the row and locale, slugged.
    #[must_use]
    pub fn suffix_using(
        mut self,
        suffix: impl Fn(&SlugRow<'_, M>, Option<&str>) -> String + Send + Sync + 'static,
    ) -> Self {
        self.suffix = Some(Affix::Computed(Arc::new(suffix)));
        self
    }

    /// Unique across the table.
    #[must_use]
    pub const fn unique(mut self) -> Self {
        self.uniqueness = Some(Uniqueness::Global);
        self
    }

    /// Unique among rows with the same value in `column` (call again for more columns).
    #[must_use]
    pub fn unique_within(mut self, column: impl IntoScope<M>) -> Self {
        self.uniqueness = Some(Uniqueness::Scoped);
        self.scope_columns.push(column.into_scope());
        self
    }

    /// Unique among rows matching the condition the closure builds from the row.
    #[must_use]
    pub fn unique_where(mut self, scope: impl Fn(&SlugRow<'_, M>) -> Condition + Send + Sync + 'static) -> Self {
        self.uniqueness = Some(Uniqueness::Scoped);
        self.scope = Some(Arc::new(scope));
        self
    }

    /// Duplicates allowed.
    #[must_use]
    pub const fn not_unique(mut self) -> Self {
        self.uniqueness = Some(Uniqueness::None);
        self
    }

    /// Each locale's slug is unique within that locale.
    #[must_use]
    pub fn per_locale_uniqueness(mut self) -> Self {
        self.locale_uniqueness = Some(LocaleUniqueness::PerLocale);
        self
    }

    /// A slug is unique across every locale.
    #[must_use]
    pub fn unique_across_locales(mut self) -> Self {
        self.locale_uniqueness = Some(LocaleUniqueness::AcrossLocales);
        self
    }

    /// Soft-deleted rows keep their slugs taken (the default).
    #[must_use]
    pub const fn include_trashed(mut self, on: bool) -> Self {
        self.include_trashed = Some(on);
        self
    }

    /// Soft-deleted rows (a set `deleted_at`) free their slugs; restoring one re-checks its slug.
    #[must_use]
    pub const fn exclude_trashed(mut self, deleted_at: Column<M, Option<Timestamp>>) -> Self {
        self.include_trashed = Some(false);
        self.trashed = Some(deleted_at);
        self
    }

    /// Names the soft-delete column without changing whether trashed rows count.
    #[must_use]
    pub const fn soft_deletes(mut self, deleted_at: Column<M, Option<Timestamp>>) -> Self {
        self.trashed = Some(deleted_at);
        self
    }

    /// Collisions get `-2`, `-3`, … (from `start`, default 2).
    #[must_use]
    pub const fn sequential_suffix(mut self, start: Option<u32>) -> Self {
        self.suffix_strategy = Some(SuffixStrategy::Sequential);
        if let Some(start) = start {
            self.suffix_start = Some(start);
        }
        self
    }

    /// Collisions get random letters and digits.
    #[must_use]
    pub const fn random_suffix(mut self, length: Option<usize>) -> Self {
        self.suffix_strategy = Some(SuffixStrategy::Random);
        if let Some(length) = length {
            self.random_length = Some(length);
        }
        self
    }

    /// Collisions get the suffix the generator makes from the base and the attempt number.
    #[must_use]
    pub fn suffix_with(mut self, generator: impl Fn(&str, u32) -> String + Send + Sync + 'static) -> Self {
        self.suffix_strategy = Some(SuffixStrategy::Custom);
        self.suffix_generator = Some(Arc::new(generator));
        self
    }

    /// The length of random suffixes and random slugs (4–32).
    #[must_use]
    pub const fn random_length(mut self, chars: usize) -> Self {
        self.random_length = Some(chars);
        self
    }

    /// Generate on create.
    #[must_use]
    pub const fn on_create(mut self, on: bool) -> Self {
        self.on_create = Some(on);
        self
    }

    /// When an update regenerates the slug.
    #[must_use]
    pub const fn on_update(mut self, policy: UpdatePolicy) -> Self {
        self.on_update = Some(policy);
        self
    }

    /// Never regenerate on update.
    #[must_use]
    pub const fn immutable(self) -> Self {
        self.on_update(UpdatePolicy::Never)
    }

    /// Regenerate when a source changes.
    #[must_use]
    pub const fn regenerate_on_update(self) -> Self {
        self.on_update(UpdatePolicy::WhenSourceChanges)
    }

    /// What happens to a slug given by hand.
    #[must_use]
    pub const fn manual(mut self, policy: ManualSlugPolicy) -> Self {
        self.manual = Some(policy);
        self
    }

    /// What happens when the sources produce an empty slug.
    #[must_use]
    pub const fn when_empty_source(mut self, policy: EmptySourcePolicy) -> Self {
        self.empty_source = Some(policy);
        self
    }

    /// Lock the slug of a stored row when the closure says so.
    #[must_use]
    pub fn lock_when(mut self, when: impl Fn(&SlugRow<'_, M>) -> bool + Send + Sync + 'static) -> Self {
        self.lock_when = Some(Arc::new(when));
        self
    }

    /// Lock the slug of every stored row.
    #[must_use]
    pub const fn locked(mut self, on: bool) -> Self {
        self.locked = on;
        self
    }

    /// Skip this definition when the closure says so.
    #[must_use]
    pub fn skip_when(mut self, when: impl Fn(&SlugRow<'_, M>) -> bool + Send + Sync + 'static) -> Self {
        self.skip_when = Some(Arc::new(when));
        self
    }

    /// Which locales a locale-map slug is generated for.
    #[must_use]
    pub fn locales(mut self, locales: TargetLocales) -> Self {
        self.locales = Some(Targets::Policy(locales));
        self
    }

    /// Generate a locale-map slug for exactly these locales.
    #[must_use]
    pub fn locales_list<S: Into<String>>(mut self, locales: impl IntoIterator<Item = S>) -> Self {
        self.locales = Some(Targets::Fixed(locales.into_iter().map(Into::into).collect()));
        self
    }

    /// Generate a locale-map slug for the locales the closure picks from the row.
    #[must_use]
    pub fn locales_using(mut self, locales: impl Fn(&SlugRow<'_, M>) -> Vec<String> + Send + Sync + 'static) -> Self {
        self.locales = Some(Targets::Computed(Arc::new(locales)));
        self
    }

    /// Which locales a lookup falls back through.
    #[must_use]
    pub fn fallback(mut self, chain: LocaleFallback) -> Self {
        self.fallback = Some(chain);
        self
    }

    /// The fallback locale (`None`: the configured one).
    #[must_use]
    pub fn fallback_locale(mut self, locale: Option<&str>) -> Self {
        self.fallback_locale = Some(locale.map(str::to_owned));
        self
    }

    /// Route binding resolves this column.
    #[must_use]
    pub const fn route_key(mut self, on: bool) -> Self {
        self.route_key = on;
        self
    }

    /// Route binding falls back to the primary key when no slug matches.
    #[must_use]
    pub const fn bind_by_key_fallback(mut self, on: bool) -> Self {
        self.key_fallback = Some(on);
        self
    }

    /// Keep replaced slugs in the history.
    #[must_use]
    pub const fn keep_history(mut self, on: bool) -> Self {
        self.keep_history = Some(on);
        self
    }

    /// Route binding redirects a historical slug to the current one.
    #[must_use]
    pub const fn redirect_from_history(mut self, on: bool) -> Self {
        self.redirect_from_history = Some(on);
        self
    }

    /// Never hand out a slug another row used before.
    #[must_use]
    pub const fn avoid_historical_slugs(mut self, on: bool) -> Self {
        self.avoid_historical = Some(on);
        self
    }

    /// How often a write retries after a unique-index collision (0–20).
    #[must_use]
    pub const fn retries(mut self, times: u32) -> Self {
        self.retries = Some(times);
        self
    }

    /// The definition with every default filled in from `config`.
    ///
    /// # Errors
    ///
    /// [`SluggableError::InvalidDefinition`] for an invalid option, with the PHP twin's message.
    // One line per option, mirroring the PHP resolver; splitting it would scatter the defaults.
    #[allow(clippy::too_many_lines)]
    pub fn resolve(&self, config: &SluggableConfig) -> Result<ResolvedDefinition<M>, SluggableError> {
        let column = self.column.name();
        let separator = self.separator.clone().unwrap_or_else(|| config.separator.clone());
        if !SEPARATOR.is_match(&separator) {
            return Err(SluggableError::invalid(format!(
                "The slug separator [{}] is invalid: use 1-3 characters from \"-\", \".\", \"_\", \"~\".",
                separator.chars().take(10).collect::<String>()
            )));
        }
        let string_only = if self.locale_uniqueness == Some(LocaleUniqueness::AcrossLocales) {
            Some("uniqueAcrossLocales")
        } else if self.locales.is_some() {
            Some("locales")
        } else {
            None
        };
        if !self.column.is_map()
            && let Some(option) = string_only
        {
            return Err(SluggableError::invalid(format!(
                "The locale option [{option}] applies to locale-map slugs only, but [{column}] is a string column."
            )));
        }
        if self.sources.iter().any(|source| source.column == Some(column)) {
            return Err(SluggableError::invalid(format!(
                "The slug [{column}] uses itself as its source."
            )));
        }
        let uniqueness = self.uniqueness.unwrap_or(config.uniqueness);
        if uniqueness == Uniqueness::Scoped && self.scope_columns.is_empty() && self.scope.is_none() {
            return Err(SluggableError::invalid(format!(
                "The slug [{column}] is scoped but names no scope column or closure."
            )));
        }
        let suffix_strategy = self.suffix_strategy.unwrap_or(config.suffix);
        if suffix_strategy == SuffixStrategy::Custom && self.suffix_generator.is_none() {
            return Err(SluggableError::invalid(format!(
                "The slug [{column}] uses the custom suffix strategy without suffixUsing()."
            )));
        }
        let random_length = self
            .random_length
            .unwrap_or_else(|| usize::try_from(config.random_length.get()).unwrap_or(8));
        if !(4..=32).contains(&random_length) {
            return Err(invalid_option("randomLength", "use 4-32 characters"));
        }
        let retries = self
            .retries
            .unwrap_or_else(|| u32::try_from(config.retries.get()).unwrap_or(3));
        if retries > 20 {
            return Err(invalid_option("retries", "use 0-20"));
        }
        let suffix_start = self
            .suffix_start
            .unwrap_or_else(|| u32::try_from(config.suffix_start.get()).unwrap_or(2));
        if !(1..=1000).contains(&suffix_start) {
            return Err(invalid_option("suffixStart", "use 1-1000"));
        }
        let max_words = self
            .max_words
            .unwrap_or_else(|| config.max_words.map(|words| usize::try_from(words.get()).unwrap_or(1)));
        if max_words == Some(0) {
            return Err(invalid_option("maxWords", "use at least 1"));
        }
        let max_length = self
            .max_length
            .unwrap_or_else(|| usize::try_from(config.max_length.get()).unwrap_or(255));
        let no_room = || {
            SluggableError::invalid(format!(
                "The slug [{column}] has maxLength {max_length}, which is below 8 or leaves no room next to its prefix/suffix."
            ))
        };
        if !(8..=2048).contains(&max_length) {
            return Err(no_room());
        }

        let mut reserved: Vec<String> = config.reserved.iter().map(|word| word.trim().to_lowercase()).collect();
        reserved.extend(self.reserved.iter().cloned());
        reserved.retain(|word| !word.is_empty());

        // The definition's own flag gates redirect and reuse (PHP's `$historyEnabled`).
        let history = self.keep_history.unwrap_or(config.history);
        if history && max_length > HISTORY_SLUG_LENGTH {
            return Err(invalid_option(
                "maxLength",
                "slug history stores at most 255 characters; lower maxLength or turn history off",
            ));
        }
        let resolved = ResolvedDefinition {
            column: self.column.clone(),
            sources: self.sources.clone(),
            source_locale: self.source_locale.clone(),
            format: SlugFormat {
                separator,
                max_length,
                max_words,
                dictionary: self.dictionary.clone().unwrap_or_else(|| config.dictionary_pairs()),
                lowercase: self.lowercase.unwrap_or(config.lowercase),
                unicode: self.unicode.unwrap_or(config.unicode),
                reserved,
                slugger: self.slugger.clone(),
                max_source_length: usize::try_from(config.max_source_length.get()).unwrap_or(2000),
            },
            // A locale map transliterates each locale with its own language; only a string slug
            // falls back to the configured one.
            language: match &self.language {
                Language::Default if self.column.is_map() => Language::Fixed(None),
                Language::Default => {
                    Language::Fixed(Some(config.language.clone()).filter(|language| !language.is_empty()))
                }
                other => other.clone(),
            },
            prefix: self.prefix.clone(),
            suffix: self.suffix.clone(),
            uniqueness,
            scope_columns: self.scope_columns.clone(),
            scope: self.scope.clone(),
            locale_uniqueness: self.locale_uniqueness.unwrap_or(config.locale_uniqueness),
            include_trashed: self.include_trashed.unwrap_or(config.include_trashed) || self.trashed.is_none(),
            trashed: self.trashed,
            suffix_strategy,
            suffix_start,
            random_length,
            suffix_generator: self.suffix_generator.clone(),
            sequential_probes: u32::try_from(config.sequential_probes.get()).unwrap_or(50),
            probe_batch: u32::try_from(config.probe_batch.get()).unwrap_or(10),
            random_attempts: u32::try_from(config.random_attempts.get()).unwrap_or(10),
            on_create: self.on_create.unwrap_or(config.on_create),
            on_update: self.on_update.unwrap_or(config.on_update),
            manual: self.manual.unwrap_or(config.manual),
            empty_source: self.empty_source.unwrap_or(config.empty_source),
            lock_when: self.lock_when.clone(),
            locked: self.locked,
            skip_when: self.skip_when.clone(),
            locales: self.locales.clone().unwrap_or(Targets::Policy(config.target_locales)),
            fallback: self.fallback.unwrap_or(config.locale_fallback),
            fallback_locale: self.fallback_locale.clone().unwrap_or_default(),
            route_key: self.route_key,
            key_fallback: self.key_fallback.unwrap_or(config.key_fallback),
            keep_history: history,
            redirect_from_history: history && self.redirect_from_history.unwrap_or(config.history_redirect),
            avoid_historical: history && self.avoid_historical.unwrap_or(config.avoid_reuse),
            retries,
        };
        // As PHP's `assertLength`: a non-empty fixed affix takes its slugged length plus a
        // separator (`Щ` slugs to `shch`, so the raw length undercounts).
        if resolved.fixed_affix_room() >= max_length {
            return Err(no_room());
        }
        Ok(resolved)
    }
}

/// The length of `slug_history.slug`.
const HISTORY_SLUG_LENGTH: usize = 255;

fn invalid_option(option: &str, reason: &str) -> SluggableError {
    SluggableError::invalid(format!("The slug option [{option}] is invalid: {reason}."))
}

/// The slug definitions of a model.
pub struct SlugOptions<M> {
    pub(crate) definitions: Vec<SlugDefinition<M>>,
}

impl<M: Model> SlugOptions<M> {
    /// Options with these definitions.
    pub fn new(definitions: impl IntoIterator<Item = SlugDefinition<M>>) -> Self {
        Self {
            definitions: definitions.into_iter().collect(),
        }
    }

    /// Adds a definition.
    #[must_use]
    pub fn and(mut self, definition: SlugDefinition<M>) -> Self {
        self.definitions.push(definition);
        self
    }

    /// Every definition, resolved.
    ///
    /// # Errors
    ///
    /// [`SluggableError::InvalidDefinition`] for an invalid definition, a column declared twice
    /// or more than one route key.
    pub fn resolve(&self, config: &SluggableConfig) -> Result<Vec<ResolvedDefinition<M>>, SluggableError> {
        let mut seen: Vec<&str> = Vec::new();
        for definition in &self.definitions {
            let column = definition.column_name();
            if seen.contains(&column) {
                return Err(SluggableError::invalid(format!(
                    "[{}] declares the slug column [{column}] more than once.",
                    M::META.morph
                )));
            }
            seen.push(column);
        }
        if self
            .definitions
            .iter()
            .filter(|definition| definition.route_key)
            .count()
            > 1
        {
            return Err(SluggableError::invalid(format!(
                "[{}] marks more than one slug column as routeKey().",
                M::META.morph
            )));
        }
        self.definitions
            .iter()
            .map(|definition| definition.resolve(config))
            .collect()
    }
}

/// A definition with every default filled in.
// One flag per PHP definition option.
#[allow(clippy::struct_excessive_bools)]
pub struct ResolvedDefinition<M> {
    pub(crate) column: SlugColumn<M>,
    pub(crate) sources: Vec<Source<M>>,
    pub(crate) source_locale: Option<String>,
    /// The formatting options.
    pub format: SlugFormat,
    language: Language,
    prefix: Option<Affix<M>>,
    suffix: Option<Affix<M>>,
    /// Where the slug must be unique.
    pub uniqueness: Uniqueness,
    pub(crate) scope_columns: Vec<Arc<dyn ScopePart<M>>>,
    pub(crate) scope: Option<ScopeFn<M>>,
    /// Whether one locale's slug may repeat another's.
    pub locale_uniqueness: LocaleUniqueness,
    /// Whether soft-deleted rows keep their slugs taken.
    pub include_trashed: bool,
    pub(crate) trashed: Option<Column<M, Option<Timestamp>>>,
    /// How collision suffixes are made.
    pub suffix_strategy: SuffixStrategy,
    /// The first sequential suffix.
    pub suffix_start: u32,
    /// The length of random suffixes and slugs.
    pub random_length: usize,
    suffix_generator: Option<SuffixFn>,
    /// Sequential suffixes probed before random ones.
    pub sequential_probes: u32,
    /// Candidates probed per query.
    pub probe_batch: u32,
    /// Random suffixes tried before giving up.
    pub random_attempts: u32,
    /// Generate on create.
    pub on_create: bool,
    /// When an update regenerates.
    pub on_update: UpdatePolicy,
    /// What happens to a slug given by hand.
    pub manual: ManualSlugPolicy,
    /// What happens when the sources produce an empty slug.
    pub empty_source: EmptySourcePolicy,
    lock_when: Option<RowCheck<M>>,
    locked: bool,
    skip_when: Option<RowCheck<M>>,
    pub(crate) locales: Targets<M>,
    /// Which locales a lookup falls back through.
    pub fallback: LocaleFallback,
    fallback_locale: Option<String>,
    /// Route binding resolves this column.
    pub route_key: bool,
    /// Route binding falls back to the primary key.
    pub key_fallback: bool,
    /// Replaced slugs go to the history.
    pub keep_history: bool,
    /// Historical slugs redirect.
    pub redirect_from_history: bool,
    /// Slugs from the history aren't handed out again.
    pub avoid_historical: bool,
    /// Retries after a unique-index collision.
    pub retries: u32,
}

impl<M> ResolvedDefinition<M> {
    /// The slug column's name.
    pub fn column_name(&self) -> &'static str {
        self.column.name()
    }

    /// Whether the slug is a locale map.
    pub fn is_localized(&self) -> bool {
        self.column.is_map()
    }

    /// Whether slugs must be unique.
    pub fn is_unique(&self) -> bool {
        self.uniqueness != Uniqueness::None
    }

    /// The scope column names.
    pub fn scope_column_names(&self) -> Vec<&'static str> {
        self.scope_columns.iter().map(|column| column.name()).collect()
    }

    /// The transliteration language for `locale` (`pt-BR` reads `pt_BR`).
    pub fn language_for(&self, locale: Option<&str>) -> Option<String> {
        let from_locale = || locale.map(|locale| locale.replace('-', "_"));
        match &self.language {
            Language::Computed(language) => language(locale)
                .filter(|language| !language.is_empty())
                .or_else(from_locale),
            Language::Fixed(Some(language)) => Some(language.clone()),
            Language::Fixed(None) | Language::Default => from_locale().or_else(|| Some("en".to_owned())),
        }
    }

    /// The fallback locale: the definition's, else the configured one.
    pub fn fallback_locale_for(&self, locales: &dyn SlugLocales) -> Option<String> {
        self.fallback_locale
            .clone()
            .filter(|locale| !locale.is_empty())
            .or_else(|| locales.fallback())
            .filter(|locale| !locale.is_empty())
    }

    /// Every locale a lookup may resolve: current, fallback, supported and the fixed targets.
    pub fn resolvable_locales(&self, locales: &dyn SlugLocales, current: Option<&str>) -> Vec<String> {
        let mut all = vec![current.map_or_else(|| locales.current(), str::to_owned)];
        all.extend(self.fallback_locale_for(locales));
        all.extend(locales.supported());
        if let Targets::Fixed(fixed) = &self.locales {
            all.extend(fixed.iter().cloned());
        }
        distinct(all)
    }

    /// The locales a lookup tries, in order.
    pub fn chain(&self, locales: &dyn SlugLocales, current: Option<&str>) -> Vec<String> {
        let current = current.map_or_else(|| locales.current(), str::to_owned);
        match self.fallback {
            LocaleFallback::Any => self.resolvable_locales(locales, Some(&current)),
            LocaleFallback::Fallback => {
                let mut chain = vec![current];
                chain.extend(self.fallback_locale_for(locales));
                distinct(chain)
            }
            LocaleFallback::None => distinct(vec![current]),
        }
    }

    pub(crate) fn is_locked_for(&self, row: &SlugRow<'_, M>) -> bool {
        self.locked || self.lock_when.as_ref().is_some_and(|when| when(row))
    }

    pub(crate) fn should_skip(&self, row: &SlugRow<'_, M>) -> bool {
        self.skip_when.as_ref().is_some_and(|when| when(row))
    }

    /// The room the fixed, non-empty prefix and suffix take, each with its separator.
    fn fixed_affix_room(&self) -> usize {
        let language = self.language_for(None);
        [&self.prefix, &self.suffix]
            .into_iter()
            .filter_map(|affix| match affix {
                Some(Affix::Fixed(text)) if !text.is_empty() => Some(
                    crate::slugger::affix(text, &self.format, language.as_deref())
                        .chars()
                        .count()
                        + self.format.separator.chars().count(),
                ),
                _ => None,
            })
            .sum()
    }

    pub(crate) fn affixes(&self, row: &SlugRow<'_, M>, locale: Option<&str>) -> (String, String) {
        let render = |affix: &Option<Affix<M>>| -> String {
            let raw = match affix {
                None => return String::new(),
                Some(Affix::Fixed(text)) => text.clone(),
                Some(Affix::Computed(compute)) => compute(row, locale),
            };
            if raw.is_empty() {
                return String::new();
            }
            crate::slugger::affix(&raw, &self.format, self.language_for(locale).as_deref())
        };
        (render(&self.prefix), render(&self.suffix))
    }

    pub(crate) fn suffix_for(&self, base: &str, attempt: u32) -> String {
        match (&self.suffix_generator, self.suffix_strategy) {
            (Some(generator), SuffixStrategy::Custom) => generator(base, attempt),
            _ => (self.suffix_start + attempt - 1).to_string(),
        }
    }

    /// The pattern a slug matches when it is `base`, or `base` plus a collision suffix.
    pub fn suffix_pattern(&self, base: &str) -> Regex {
        let separator = regex::escape(&self.format.separator);
        let quoted = regex::escape(base);
        let alphabet = if self.format.lowercase {
            "[a-z0-9]"
        } else {
            "[A-Za-z0-9]"
        };
        let random = format!("{alphabet}{{{}}}", self.random_length);
        let suffix = match self.suffix_strategy {
            SuffixStrategy::Sequential => format!(r"(?:\d+|{random})"),
            SuffixStrategy::Random => random,
            SuffixStrategy::Custom => ".+".to_owned(),
        };
        pattern(&format!(r"\A{quoted}(?:{separator}{suffix})?\z"))
    }
}

fn distinct(locales: Vec<String>) -> Vec<String> {
    let mut seen = Vec::with_capacity(locales.len());
    for locale in locales {
        if !locale.is_empty() && !seen.contains(&locale) {
            seen.push(locale);
        }
    }
    seen
}

pub(crate) fn valid_locales(keys: impl IntoIterator<Item = String>) -> Vec<String> {
    keys.into_iter().filter(|key| is_locale(key)).collect()
}

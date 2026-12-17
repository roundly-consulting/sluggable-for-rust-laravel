//! Validation rules for slugs a user types: [`ValidSlug`] (the format) and [`UniqueSlug`] (not
//! taken), with the PHP twin's checks and messages (`sluggable::validation.*`).

use std::marker::PhantomData;
use std::sync::Arc;

use laravel::db::{Condition, col};
use laravel::model::Model;
use laravel::validation::{Field, InputNumber, InputValue, Message, RuleError, ValidationRule};
use package_toolkit_for_rust_laravel::translation::trans_with;

use crate::definition::ScopePart;
use crate::enums::ManualSlugPolicy;
use crate::generator;
use crate::lifecycle::{self, Sluggable};
use crate::locales::{is_locale, locale_identifier};
use crate::manager::ModelSlugs;
use crate::row::{LocaleMap, SlugRow};
use crate::slugger::{self, SlugFormat};
use crate::{NAMESPACE, SluggableError};

fn message(key: &str, replace: &[(&str, &str)]) -> Message {
    // `:attribute` is left for the validator; every other placeholder is filled here.
    Message::new(trans_with(&format!("{NAMESPACE}::validation.{key}"), replace))
}

/// The value is a slug as the package would write it: within the length, not reserved, and
/// already normalized. Applies to a string and to every string of a locale map.
#[derive(Debug, Clone)]
pub struct ValidSlug {
    format: SlugFormat,
}

impl Default for ValidSlug {
    fn default() -> Self {
        Self::new("-", 255, false, true, Vec::<String>::new())
    }
}

impl ValidSlug {
    /// A rule with this format; `reserved` adds to the configured reserved slugs.
    pub fn new(
        separator: &str,
        max_length: usize,
        unicode: bool,
        lowercase: bool,
        reserved: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        let config = lifecycle::config();
        let reserved = config
            .reserved
            .iter()
            .cloned()
            .chain(reserved.into_iter().map(Into::into))
            .map(|word| word.to_lowercase())
            .collect();
        let source = usize::try_from(config.max_source_length.get()).unwrap_or(usize::MAX);
        Self {
            format: SlugFormat {
                separator: separator.to_owned(),
                max_length,
                max_words: None,
                dictionary: Vec::new(),
                lowercase,
                unicode,
                reserved,
                slugger: None,
                max_source_length: source.max(max_length),
            },
        }
    }

    /// A rule with the format of `M`'s slug `column` (default: the route-key column).
    ///
    /// # Errors
    ///
    /// An invalid definition or an unknown column.
    pub fn of<M: Sluggable>(column: Option<&str>) -> Result<Self, SluggableError> {
        let format = ModelSlugs::<M>::new().definition(column)?.format;
        Ok(Self {
            format: SlugFormat {
                dictionary: Vec::new(),
                max_words: None,
                slugger: None,
                max_source_length: format.max_source_length.max(format.max_length),
                ..format
            },
        })
    }

    fn check(&self, field: &Field<'_>, value: &str) -> Result<(), RuleError> {
        if value.chars().count() > self.format.max_length {
            return Err(field.reject(message("too_long", &[("max", &self.format.max_length.to_string())])));
        }
        if slugger::is_reserved(value, &self.format) {
            return Err(field.reject(message("reserved", &[])));
        }
        // Transliteration is not re-applied: an ASCII slug is already ASCII, and a unicode slug
        // keeps its letters.
        if value.is_empty() || !slugger::is_normalized(value, &self.format, None) {
            return Err(field.reject(message("format", &[])));
        }
        Ok(())
    }
}

impl ValidationRule for ValidSlug {
    // The trait's method is async; this check needs no I/O.
    #[allow(clippy::unused_async_trait_impl)]
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let Some(input) = field.value else {
            return Ok(());
        };
        if let Some(value) = input.as_str() {
            self.check(field, value)
        } else if let Some(values) = input.as_array() {
            values
                .iter()
                .filter_map(InputValue::as_str)
                .try_for_each(|value| self.check(field, value))
        } else if let Some(values) = input.as_object() {
            values
                .values()
                .filter_map(InputValue::as_str)
                .try_for_each(|value| self.check(field, value))
        } else {
            Ok(())
        }
    }
}

/// A scope value given to [`UniqueSlug::where_scope`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScopeValue {
    /// An integer column value.
    Integer(i64),
    /// A text column value.
    Text(String),
    /// `NULL`.
    Null,
}

impl From<i64> for ScopeValue {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<&str> for ScopeValue {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for ScopeValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl ScopeValue {
    /// The condition on the scope column, bound with the column's own type; a value the column
    /// can't hold matches no row.
    fn condition<M>(&self, scope: &dyn ScopePart<M>) -> Condition {
        let value = match self {
            Self::Integer(value) => serde_json::Value::from(*value),
            Self::Text(value) => serde_json::Value::String(value.clone()),
            Self::Null => serde_json::Value::Null,
        };
        scope.condition_for(&value).unwrap_or_else(|| {
            let column = col(scope.name());
            column.clone().is_null() & column.is_not_null()
        })
    }

    fn from_input(value: &InputValue) -> Option<Self> {
        if value.is_null() {
            Some(Self::Null)
        } else if let Some(text) = value.as_str() {
            Some(Self::Text(text.to_owned()))
        } else {
            value.as_number().and_then(InputNumber::as_i64).map(Self::Integer)
        }
    }
}

/// The slug isn't taken in `M`'s slug `column`: the scope, trash and history rules of the
/// definition apply, and a normalizing definition checks the normalized slug.
pub struct UniqueSlug<M: Model> {
    column: Option<String>,
    ignore: Option<M::Key>,
    within: Option<M>,
    wheres: Vec<(String, ScopeValue)>,
    from_input: Vec<String>,
    locale: Option<String>,
    model: PhantomData<fn() -> M>,
}

impl<M: Model> std::fmt::Debug for UniqueSlug<M> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("UniqueSlug")
            .field("model", &M::META.morph)
            .field("column", &self.column)
            .field("locale", &self.locale)
            .finish_non_exhaustive()
    }
}

impl<M: Sluggable> Default for UniqueSlug<M> {
    fn default() -> Self {
        Self::new()
    }
}

impl<M: Sluggable> UniqueSlug<M> {
    /// The rule for the route-key (else first) slug column.
    pub const fn new() -> Self {
        Self {
            column: None,
            ignore: None,
            within: None,
            wheres: Vec::new(),
            from_input: Vec::new(),
            locale: None,
            model: PhantomData,
        }
    }

    /// The rule for slug column `column`.
    #[must_use]
    pub fn column(mut self, column: impl Into<String>) -> Self {
        self.column = Some(column.into());
        self
    }

    /// Doesn't count the row with this key (the one being edited).
    #[must_use]
    pub fn ignore(mut self, key: M::Key) -> Self {
        self.ignore = Some(key);
        self
    }

    /// Ignores `model` and takes the scope values from it.
    #[must_use]
    pub fn ignore_model(mut self, model: &M) -> Self {
        self.ignore = Some(M::META.key.get(model).clone());
        self.within = Some(model.clone());
        self
    }

    /// Takes the scope values (and a `unique_where` scope) from `model`.
    #[must_use]
    pub fn within(mut self, model: &M) -> Self {
        self.within = Some(model.clone());
        self
    }

    /// Gives a scope column's value outright.
    #[must_use]
    pub fn where_scope(mut self, column: impl Into<String>, value: impl Into<ScopeValue>) -> Self {
        self.wheres.push((column.into(), value.into()));
        self
    }

    /// Reads these scope columns from the request's other fields.
    #[must_use]
    pub fn scope_from_input(mut self, columns: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.from_input.extend(columns.into_iter().map(Into::into));
        self
    }

    /// Checks one locale of a locale-map slug only.
    ///
    /// # Errors
    ///
    /// [`SluggableError::InvalidLocale`] for an invalid locale.
    pub fn locale(mut self, locale: &str) -> Result<Self, SluggableError> {
        self.locale = Some(locale_identifier(locale)?);
        Ok(self)
    }

    fn scope_values(
        &self,
        field: &Field<'_>,
        scope_columns: &[Arc<dyn ScopePart<M>>],
    ) -> Result<Vec<(String, Condition)>, SluggableError> {
        let mut values = Vec::new();
        for scope in scope_columns {
            let column = &scope.name();
            if let Some((_, value)) = self.wheres.iter().find(|(name, _)| name == column) {
                values.push(((*column).to_owned(), value.condition(scope.as_ref())));
            } else if self.within.is_some() {
                // Read from the model through the scope column itself.
            } else if let Some(value) = self
                .from_input
                .iter()
                .any(|name| name == column)
                .then(|| field.input.get(*column).or_else(|| field.get(column)))
                .flatten()
                .and_then(ScopeValue::from_input)
            {
                values.push(((*column).to_owned(), value.condition(scope.as_ref())));
            } else {
                return Err(SluggableError::invalid(format!(
                    "UniqueSlug needs a value for the scope column [{column}]: pass it with where_scope(), within() or scope_from_input()."
                )));
            }
        }
        Ok(values)
    }

    async fn is_taken(&self, field: &Field<'_>, locale: Option<&str>, value: &str) -> Result<bool, SluggableError> {
        let definition = ModelSlugs::<M>::new().definition(self.column.as_deref())?;
        if definition.scope.is_some() && self.within.is_none() {
            return Err(SluggableError::invalid(
                "UniqueSlug needs a value for the scope column [uniqueWhere closure]: pass it with where_scope(), within() or scope_from_input().",
            ));
        }
        let candidate = if definition.manual == ManualSlugPolicy::Normalize {
            let normalized = slugger::slugify(
                value,
                &definition.format,
                definition.language_for(locale).as_deref(),
                locale,
            )?;
            if normalized.is_empty() {
                value.to_owned()
            } else {
                normalized
            }
        } else {
            value.to_owned()
        };
        let locales = lifecycle::locales().await;
        let row = self.within.as_ref().map_or(SlugRow::Empty, SlugRow::Model);
        let mut probe = generator::probe(
            row,
            self.ignore.clone(),
            &definition,
            locale,
            &LocaleMap::new(),
            locales.as_ref(),
        );
        probe.locales = locales.supported();
        probe.scope_values = self.scope_values(field, &definition.scope_columns)?;
        generator::is_taken(&probe, &definition, locale, &candidate).await
    }
}

impl<M: Sluggable> ValidationRule for UniqueSlug<M> {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let definition = ModelSlugs::<M>::new().definition(self.column.as_deref())?;
        if !definition.is_localized() {
            if let Some(value) = field.value.and_then(InputValue::as_str)
                && !value.is_empty()
                && self.is_taken(field, None, value).await?
            {
                return Err(field.reject(message("unique", &[])));
            }
            return Ok(());
        }
        let locales = lifecycle::locales().await;
        let map: Vec<(String, String)> = if let Some(value) = field.value.and_then(InputValue::as_str) {
            vec![(
                self.locale.clone().unwrap_or_else(|| locales.current()),
                value.to_owned(),
            )]
        } else if let Some(values) = field.value.and_then(InputValue::as_object) {
            values
                .iter()
                .filter_map(|(locale, value)| value.as_str().map(|value| (locale.clone(), value.to_owned())))
                .collect()
        } else {
            Vec::new()
        };
        let supported = locales.supported();
        for (locale, slug) in map {
            if slugger::php_trim(&slug).is_empty() || !is_locale(&locale) {
                continue;
            }
            let wanted = match &self.locale {
                Some(only) => *only == locale,
                None => supported.contains(&locale),
            };
            if wanted && self.is_taken(field, Some(&locale), &slug).await? {
                return Err(field.reject(message("unique_locale", &[("locale", &locale)])));
            }
        }
        Ok(())
    }
}

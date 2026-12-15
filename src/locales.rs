//! Which locales slugs are generated and resolved in.

use std::sync::LazyLock;

use package_toolkit_for_rust_laravel::locale;
use regex::Regex;

use crate::SluggableError;
use crate::config::SluggableConfig;
use crate::support::pattern;

static LOCALE: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A[a-z]{2,3}(?:[_-][A-Za-z0-9]{2,8})*\z"));
static IDENTIFIER: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A[A-Za-z_][A-Za-z0-9_]{0,63}\z"));

/// The locales an application slugs in. Bind your own `Arc<dyn SlugLocales>` to take them from
/// somewhere else (a tenant, a translation package).
pub trait SlugLocales: Send + Sync {
    /// Every supported locale.
    fn supported(&self) -> Vec<String>;
    /// The fallback locale, if any.
    fn fallback(&self) -> Option<String>;
    /// The current locale.
    fn current(&self) -> String;
    /// Whether a locale-map slug may be written in `locale`. The default accepts every
    /// well-formed locale; a source with a strict list (translatable's `strict_locales`) refuses
    /// the others, and the write fails with [`SluggableError::UnsupportedLocale`].
    fn accepts(&self, locale: &str) -> bool {
        let _ = locale;
        true
    }
}

/// The default: `SLUGGABLE_SUPPORTED_LOCALES` (else `APP_LOCALE` + `APP_FALLBACK_LOCALE`),
/// `SLUGGABLE_FALLBACK_LOCALE` (else `APP_FALLBACK_LOCALE`) and the toolkit's current locale.
#[derive(Debug, Clone, Default)]
pub struct ConfigSlugLocales {
    config: Option<SluggableConfig>,
}

impl ConfigSlugLocales {
    /// The locales from `config`.
    pub const fn new(config: SluggableConfig) -> Self {
        Self { config: Some(config) }
    }
}

impl SlugLocales for ConfigSlugLocales {
    fn supported(&self) -> Vec<String> {
        let configured: Vec<String> = self
            .config
            .iter()
            .flat_map(|config| config.supported_locales.iter())
            .map(|locale| locale.trim().to_owned())
            .filter(|locale| !locale.is_empty())
            .collect();
        let locales = if configured.is_empty() {
            let app = locale::config();
            vec![app.locale, app.fallback_locale]
        } else {
            configured
        };
        let mut distinct: Vec<String> = Vec::new();
        for locale in locales {
            if !locale.is_empty() && !distinct.contains(&locale) {
                distinct.push(locale);
            }
        }
        distinct
    }

    fn fallback(&self) -> Option<String> {
        self.config
            .as_ref()
            .and_then(|config| config.fallback_locale.clone())
            .filter(|locale| !locale.is_empty())
            .or_else(|| Some(locale::config().fallback_locale))
            .filter(|locale| !locale.is_empty())
    }

    fn current(&self) -> String {
        locale::current()
    }
}

/// Whether `value` is a locale identifier (`en`, `pt-BR`, `zh_Hant_TW`), at most 35 characters.
pub fn is_locale(value: &str) -> bool {
    value.len() <= 35 && LOCALE.is_match(value)
}

/// `value` when it is a locale identifier.
///
/// # Errors
///
/// [`SluggableError::InvalidLocale`] otherwise.
pub fn locale_identifier(value: &str) -> Result<String, SluggableError> {
    if is_locale(value) {
        Ok(value.to_owned())
    } else {
        Err(SluggableError::InvalidLocale(value.chars().take(40).collect()))
    }
}

/// Whether `value` is a plain SQL identifier.
pub fn is_identifier(value: &str) -> bool {
    IDENTIFIER.is_match(value)
}

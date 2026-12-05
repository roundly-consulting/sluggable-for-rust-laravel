use laravel::config::Section;
use package_toolkit_for_rust_laravel::config::Ranged;

use crate::enums::{
    EmptySourcePolicy, KeyType, LocaleFallback, LocaleUniqueness, ManualSlugPolicy, RedirectStatus, SuffixStrategy,
    TargetLocales, Uniqueness, UpdatePolicy,
};

/// The package's settings, read from the environment: the PHP twin's `config/sluggable.php`.
///
/// Every value is a default a slug definition may override. Keys the PHP twin reads from the
/// environment keep their names (`SLUGGABLE_LANGUAGE`, `SLUGGABLE_ON_UPDATE`, …); the others get
/// `SLUGGABLE_<KEY>`. An invalid value stops the application at boot.
#[derive(Clone, Debug, Section)]
// One flag per PHP config key.
#[allow(clippy::struct_excessive_bools)]
pub struct SluggableConfig {
    /// `defaults.separator` (`SLUGGABLE_SEPARATOR`): 1–3 of `-`, `.`, `_`, `~`.
    #[env("SLUGGABLE_SEPARATOR", default = "-")]
    pub separator: String,
    /// `defaults.max_length` (`SLUGGABLE_MAX_LENGTH`, 8–2048).
    #[env("SLUGGABLE_MAX_LENGTH", default = "255")]
    pub max_length: Ranged<8, 2048>,
    /// `defaults.max_words` (`SLUGGABLE_MAX_WORDS`, 1–1000, unset for no limit).
    #[env("SLUGGABLE_MAX_WORDS")]
    pub max_words: Option<Ranged<1, 1000>>,
    /// `defaults.language` (`SLUGGABLE_LANGUAGE`): the transliteration language.
    #[env("SLUGGABLE_LANGUAGE", default = "en")]
    pub language: String,
    /// `defaults.dictionary` (`SLUGGABLE_DICTIONARY`, `key=value` pairs, comma-separated).
    #[env("SLUGGABLE_DICTIONARY", separator = ",", default = vec!["@=at".to_owned()])]
    pub dictionary: Vec<String>,
    /// `defaults.lowercase` (`SLUGGABLE_LOWERCASE`).
    #[env("SLUGGABLE_LOWERCASE", default = true)]
    pub lowercase: bool,
    /// `defaults.unicode` (`SLUGGABLE_UNICODE`).
    #[env("SLUGGABLE_UNICODE", default = false)]
    pub unicode: bool,
    /// `defaults.uniqueness` (`SLUGGABLE_UNIQUENESS`).
    #[env("SLUGGABLE_UNIQUENESS", default = "global")]
    pub uniqueness: Uniqueness,
    /// `defaults.locale_uniqueness` (`SLUGGABLE_LOCALE_UNIQUENESS`).
    #[env("SLUGGABLE_LOCALE_UNIQUENESS", default = "per_locale")]
    pub locale_uniqueness: LocaleUniqueness,
    /// `defaults.include_trashed` (`SLUGGABLE_INCLUDE_TRASHED`).
    #[env("SLUGGABLE_INCLUDE_TRASHED", default = true)]
    pub include_trashed: bool,
    /// `defaults.on_create` (`SLUGGABLE_ON_CREATE`).
    #[env("SLUGGABLE_ON_CREATE", default = true)]
    pub on_create: bool,
    /// `defaults.on_update` (`SLUGGABLE_ON_UPDATE`).
    #[env("SLUGGABLE_ON_UPDATE", default = "if_empty")]
    pub on_update: UpdatePolicy,
    /// `defaults.manual` (`SLUGGABLE_MANUAL`).
    #[env("SLUGGABLE_MANUAL", default = "normalize")]
    pub manual: ManualSlugPolicy,
    /// `defaults.empty_source` (`SLUGGABLE_EMPTY_SOURCE`).
    #[env("SLUGGABLE_EMPTY_SOURCE", default = "random")]
    pub empty_source: EmptySourcePolicy,
    /// `defaults.suffix` (`SLUGGABLE_SUFFIX`).
    #[env("SLUGGABLE_SUFFIX", default = "sequential")]
    pub suffix: SuffixStrategy,
    /// `defaults.suffix_start` (`SLUGGABLE_SUFFIX_START`, 1–1000).
    #[env("SLUGGABLE_SUFFIX_START", default = "2")]
    pub suffix_start: Ranged<1, 1000>,
    /// `defaults.random_length` (`SLUGGABLE_RANDOM_LENGTH`, 4–32).
    #[env("SLUGGABLE_RANDOM_LENGTH", default = "8")]
    pub random_length: Ranged<4, 32>,
    /// `defaults.target_locales` (`SLUGGABLE_TARGET_LOCALES`).
    #[env("SLUGGABLE_TARGET_LOCALES", default = "source")]
    pub target_locales: TargetLocales,
    /// `defaults.locale_fallback` (`SLUGGABLE_LOCALE_FALLBACK`).
    #[env("SLUGGABLE_LOCALE_FALLBACK", default = "any")]
    pub locale_fallback: LocaleFallback,
    /// `reserved` (`SLUGGABLE_RESERVED`, comma-separated).
    #[env("SLUGGABLE_RESERVED", separator = ",")]
    pub reserved: Vec<String>,
    /// `locales.supported` (`SLUGGABLE_SUPPORTED_LOCALES`, comma-separated; empty means
    /// `APP_LOCALE` and `APP_FALLBACK_LOCALE`).
    #[env("SLUGGABLE_SUPPORTED_LOCALES", separator = ",")]
    pub supported_locales: Vec<String>,
    /// `locales.fallback` (`SLUGGABLE_FALLBACK_LOCALE`; unset means `APP_FALLBACK_LOCALE`).
    #[env("SLUGGABLE_FALLBACK_LOCALE")]
    pub fallback_locale: Option<String>,
    /// `binding.key_fallback` (`SLUGGABLE_BINDING_KEY_FALLBACK`).
    #[env("SLUGGABLE_BINDING_KEY_FALLBACK", default = false)]
    pub key_fallback: bool,
    /// `limits.max_source_length` (`SLUGGABLE_MAX_SOURCE_LENGTH`, 64–100000).
    #[env("SLUGGABLE_MAX_SOURCE_LENGTH", default = "2000")]
    pub max_source_length: Ranged<64, 100_000>,
    /// `limits.sequential_probes` (`SLUGGABLE_SEQUENTIAL_PROBES`, 1–1000).
    #[env("SLUGGABLE_SEQUENTIAL_PROBES", default = "50")]
    pub sequential_probes: Ranged<1, 1000>,
    /// `limits.probe_batch` (`SLUGGABLE_PROBE_BATCH`, 1–100).
    #[env("SLUGGABLE_PROBE_BATCH", default = "10")]
    pub probe_batch: Ranged<1, 100>,
    /// `limits.random_attempts` (`SLUGGABLE_RANDOM_ATTEMPTS`, 1–100).
    #[env("SLUGGABLE_RANDOM_ATTEMPTS", default = "10")]
    pub random_attempts: Ranged<1, 100>,
    /// `concurrency.retries` (`SLUGGABLE_RETRIES`, 0–20).
    #[env("SLUGGABLE_RETRIES", default = "3")]
    pub retries: Ranged<0, 20>,
    /// `history.enabled` (`SLUGGABLE_HISTORY`).
    #[env("SLUGGABLE_HISTORY", default = false)]
    pub history: bool,
    /// `history.redirect` (`SLUGGABLE_HISTORY_REDIRECT`).
    #[env("SLUGGABLE_HISTORY_REDIRECT", default = true)]
    pub history_redirect: bool,
    /// `history.redirect_status` (`SLUGGABLE_HISTORY_REDIRECT_STATUS`: 301, 302, 307 or 308).
    #[env("SLUGGABLE_HISTORY_REDIRECT_STATUS", default = "301")]
    pub redirect_status: RedirectStatus,
    /// `history.avoid_reuse` (`SLUGGABLE_HISTORY_AVOID_REUSE`).
    #[env("SLUGGABLE_HISTORY_AVOID_REUSE", default = false)]
    pub avoid_reuse: bool,
    /// `history.prune_after_days` (`SLUGGABLE_HISTORY_PRUNE_DAYS`, 1–36500, unset keeps history).
    #[env("SLUGGABLE_HISTORY_PRUNE_DAYS")]
    pub prune_after_days: Option<Ranged<1, 36_500>>,
    /// `key_type` (`SLUGGABLE_KEY_TYPE`): `bigint`, `uuid` or `ulid`, the type of the slugged models'
    /// keys in the history. It must be the type this build stores (the `uuid-keys` / `ulid-keys`
    /// feature); another value stops the application at boot.
    #[env("SLUGGABLE_KEY_TYPE", default = "bigint")]
    pub key_type: KeyType,
}

impl SluggableConfig {
    /// The dictionary as ordered `(key, replacement)` pairs; an entry without `=` is skipped.
    pub fn dictionary_pairs(&self) -> Vec<(String, String)> {
        self.dictionary
            .iter()
            .filter_map(|entry| entry.split_once('='))
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect()
    }

    /// The settings with every default, outside an application.
    pub fn defaults() -> Self {
        Self::from_env(&laravel::config::Env::default())
    }
}

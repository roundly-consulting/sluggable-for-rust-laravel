//! The slug pipeline, byte for byte the PHP twin's `Support\Slugger` and `Support\Truncator`
//! (pinned by `tests/goldens/contract/slugify.json` and `slugger.json`).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

use icu_normalizer::ComposingNormalizerBorrowed;
use regex::Regex;

use crate::SluggableError;
use crate::ascii;
use crate::support::pattern;

/// PCRE's `\s` under `/u`: ASCII whitespace, NEL (U+0085) and the Unicode separators.
const WHITESPACE: &str = r"\t\n\x0B\x0C\r\x{85}\p{Z}";

/// Zero-width and bidi-override characters: invisible in a URL bar, so never part of a slug.
const INVISIBLE: &str = r"[\x{200B}-\x{200F}\x{202A}-\x{202E}\x{2060}-\x{2064}\x{FEFF}]";

static INVISIBLE_PATTERN: LazyLock<Regex> = LazyLock::new(|| pattern(INVISIBLE));
static CONTROLS: LazyLock<Regex> = LazyLock::new(|| pattern(&format!(r"[\p{{Cc}}--[{WHITESPACE}]]")));
static UNSAFE_SEGMENT: LazyLock<Regex> = LazyLock::new(|| pattern(&format!(r"[{WHITESPACE}\p{{Cc}}/?#%]")));

/// Separator-dependent patterns, compiled once per separator and mode.
type PatternCache = HashMap<(String, bool), Arc<Patterns>>;

static PATTERNS: LazyLock<RwLock<PatternCache>> = LazyLock::new(RwLock::default);

/// How a slug is formatted: the slice of a definition the pure pipeline needs.
#[derive(Clone)]
pub struct SlugFormat {
    /// The word separator, 1–3 of `-`, `.`, `_`, `~`.
    pub separator: String,
    /// The longest slug, in characters.
    pub max_length: usize,
    /// The most words a slug keeps, or `None` for no limit.
    pub max_words: Option<usize>,
    /// Replacements applied before slugging, in order (`@` reads `at`).
    pub dictionary: Vec<(String, String)>,
    /// Lowercase the slug.
    pub lowercase: bool,
    /// Keep Unicode letters (NFKC-normalised) instead of transliterating to ASCII.
    pub unicode: bool,
    /// Words a slug may not be, lowercased.
    pub reserved: Vec<String>,
    /// A slugger that replaces the pipeline: `(cleaned source, locale) -> slug`.
    pub slugger: Option<CustomSlugger>,
    /// The longest source read, in characters.
    pub max_source_length: usize,
}

/// A slugger that replaces the built-in pipeline.
pub type CustomSlugger = Arc<dyn Fn(&str, Option<&str>) -> String + Send + Sync>;

impl Default for SlugFormat {
    fn default() -> Self {
        Self {
            separator: "-".to_owned(),
            max_length: 255,
            max_words: None,
            dictionary: vec![("@".to_owned(), "at".to_owned())],
            lowercase: true,
            unicode: false,
            reserved: Vec::new(),
            slugger: None,
            max_source_length: 2000,
        }
    }
}

impl std::fmt::Debug for SlugFormat {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SlugFormat")
            .field("separator", &self.separator)
            .field("max_length", &self.max_length)
            .field("max_words", &self.max_words)
            .field("dictionary", &self.dictionary)
            .field("lowercase", &self.lowercase)
            .field("unicode", &self.unicode)
            .field("reserved", &self.reserved)
            .field("slugger", &self.slugger.as_ref().map(|_| "custom"))
            .field("max_source_length", &self.max_source_length)
            .finish()
    }
}

struct Patterns {
    unwanted: Regex,
    separators: Regex,
    allowed: Regex,
}

fn patterns(separator: &str, unicode: bool) -> Arc<Patterns> {
    let key = (separator.to_owned(), unicode);
    if let Some(found) = PATTERNS.read().ok().and_then(|cache| cache.get(&key).cloned()) {
        return found;
    }
    let quoted = regex::escape(separator);
    let marks = if unicode { r"\p{M}" } else { "" };
    let compiled = Arc::new(Patterns {
        unwanted: pattern(&format!(r"[^{quoted}\p{{L}}\p{{N}}{marks}{WHITESPACE}]+")),
        separators: pattern(&format!(r"[{quoted}{WHITESPACE}]+")),
        allowed: pattern(&format!(r"\A[\p{{L}}\p{{N}}{marks}{quoted}]*\z")),
    });
    if let Ok(mut cache) = PATTERNS.write() {
        cache.insert(key, compiled.clone());
    }
    compiled
}

/// The slug of `source`: cleaned, capped, transliterated (unless unicode), dictionary-mapped,
/// lowercased, stripped to letters/digits/separators, then cut to `max_words` and `max_length`
/// at a word boundary.
///
/// `language` picks the transliteration (`de` reads `ü` as `ue`); `locale` is handed to a
/// custom slugger.
pub fn slugify(
    source: &str,
    format: &SlugFormat,
    language: Option<&str>,
    locale: Option<&str>,
) -> Result<String, SluggableError> {
    let value = clean(&take_chars(source, format.max_source_length), format.unicode);
    let value = match &format.slugger {
        Some(slugger) => custom(&value, format, slugger, locale)?,
        None => pipeline(&value, format, language),
    };
    Ok(truncate(
        &limit_words(&value, format),
        format.max_length,
        &format.separator,
    ))
}

/// A prefix or suffix through the same pipeline, without the word or length limits.
pub fn affix(raw: &str, format: &SlugFormat, language: Option<&str>) -> String {
    pipeline(
        &clean(&take_chars(raw, format.max_source_length), format.unicode),
        format,
        language,
    )
}

/// Joins prefix, body, suffix and collision suffix with the separator, cutting the body so the
/// whole fits `max_length`.
///
/// # Errors
///
/// [`SluggableError::NoRoomForBody`] when the affixes alone fill `max_length`.
pub fn compose(
    body: &str,
    format: &SlugFormat,
    prefix: &str,
    suffix: &str,
    collision: Option<&str>,
) -> Result<String, SluggableError> {
    let separator = format.separator.as_str();
    let collision = collision.unwrap_or_default();
    let fixed: usize = [prefix, suffix, collision]
        .iter()
        .filter(|part| !part.is_empty())
        .map(|part| part.chars().count() + separator.chars().count())
        .sum();

    if fixed >= format.max_length {
        return Err(SluggableError::NoRoomForBody {
            fixed,
            max_length: format.max_length,
        });
    }

    let body = truncate(body, (format.max_length - fixed).max(1), separator);
    Ok([prefix, body.as_str(), suffix, collision]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(separator))
}

/// A custom collision suffix, checked to be URL-safe.
///
/// # Errors
///
/// [`SluggableError::InvalidSuffix`] when it holds anything but letters, digits and the
/// separator.
pub fn collision_suffix(suffix: String, format: &SlugFormat) -> Result<String, SluggableError> {
    if is_allowed(&suffix, format) {
        Ok(suffix)
    } else {
        Err(SluggableError::InvalidSuffix(take_chars(&suffix, 80)))
    }
}

/// Whether `value` is one of the format's reserved words (case-insensitively).
pub fn is_reserved(value: &str, format: &SlugFormat) -> bool {
    !format.reserved.is_empty() && format.reserved.contains(&value.to_lowercase())
}

/// Whether `value` is a safe URL path segment: no whitespace, control character, `/`, `?`, `#`,
/// `%` or invisible character, and not a `.` / `..` dot segment.
pub fn is_safe_segment(value: &str) -> bool {
    value != "." && value != ".." && !UNSAFE_SEGMENT.is_match(value) && !INVISIBLE_PATTERN.is_match(value)
}

/// `length` random letters and digits, lowercased when the format lowercases.
pub fn random(length: usize, lowercase: bool) -> String {
    let value = laravel::str::random(length);
    if lowercase { value.to_ascii_lowercase() } else { value }
}

/// Whether slugging `value` gives `value` back.
pub fn is_normalized(value: &str, format: &SlugFormat, language: Option<&str>) -> bool {
    slugify(value, format, language, None).is_ok_and(|slug| slug == value)
}

/// Cuts `value` to `limit` characters, at the last separator when that keeps at least half,
/// and trims separators from both ends.
pub fn truncate(value: &str, limit: usize, separator: &str) -> String {
    if limit == 0 {
        return String::new();
    }
    if value.chars().count() <= limit {
        return value.to_owned();
    }

    let mut cut = take_chars(value, limit);
    let rest = &value[cut.len()..];
    if !rest.starts_with(separator)
        && let Some(boundary) = cut.rfind(separator)
        && cut[..boundary].chars().count() >= limit / 2
    {
        cut.truncate(boundary);
    }

    trim_separator(&cut, separator)
}

/// Trims every character of the separator from both ends.
pub fn trim_separator(value: &str, separator: &str) -> String {
    value.trim_matches(|character| separator.contains(character)).to_owned()
}

/// PHP's `trim()`: spaces, tabs, line breaks, `\v` and NUL.
pub(crate) fn php_trim(value: &str) -> &str {
    value.trim_matches([' ', '\n', '\r', '\t', '\x0B', '\0'])
}

fn take_chars(value: &str, count: usize) -> String {
    value.chars().take(count).collect()
}

fn clean(value: &str, unicode: bool) -> String {
    let value = CONTROLS.replace_all(value, "");
    let value = INVISIBLE_PATTERN.replace_all(&value, "");
    if unicode {
        ComposingNormalizerBorrowed::new_nfkc().normalize(&value).into_owned()
    } else {
        value.into_owned()
    }
}

fn pipeline(value: &str, format: &SlugFormat, language: Option<&str>) -> String {
    let separator = format.separator.as_str();
    let mut value = if format.unicode {
        value.to_owned()
    } else {
        ascii::to_ascii(value, language.unwrap_or("en"))
    };

    let flip = if separator == "-" { '_' } else { '-' };
    value = collapse_runs(&value, flip, separator);

    for (key, replacement) in &format.dictionary {
        if !key.is_empty() {
            value = value.replace(key.as_str(), &format!("{separator}{replacement}{separator}"));
        }
    }

    if format.lowercase {
        value = value.to_lowercase();
    }

    let patterns = patterns(separator, format.unicode);
    let value = patterns.unwanted.replace_all(&value, "");
    let value = patterns.separators.replace_all(&value, regex::NoExpand(separator));

    trim_separator(&value, separator)
}

fn collapse_runs(value: &str, run: char, replacement: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut in_run = false;
    for character in value.chars() {
        if character == run {
            if !in_run {
                out.push_str(replacement);
            }
            in_run = true;
        } else {
            out.push(character);
            in_run = false;
        }
    }
    out
}

fn custom(
    value: &str,
    format: &SlugFormat,
    slugger: &CustomSlugger,
    locale: Option<&str>,
) -> Result<String, SluggableError> {
    let output = slugger(value, locale);
    if !is_allowed(&output, format) {
        return Err(SluggableError::InvalidCustomOutput(take_chars(&output, 80)));
    }
    Ok(trim_separator(&output, &format.separator))
}

fn is_allowed(value: &str, format: &SlugFormat) -> bool {
    patterns(&format.separator, format.unicode).allowed.is_match(value)
}

fn limit_words(value: &str, format: &SlugFormat) -> String {
    match format.max_words {
        Some(words) if !value.is_empty() && !format.separator.is_empty() => value
            .split(format.separator.as_str())
            .take(words)
            .collect::<Vec<_>>()
            .join(&format.separator),
        _ => value.to_owned(),
    }
}

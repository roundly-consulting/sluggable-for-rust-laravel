//! The package's own models.

mod slug_history;

pub use slug_history::{SlugHistory, SlugHistoryFactory};

use laravel::model::Model;

use crate::SluggableError;

#[cfg(all(feature = "ulid-keys", feature = "uuid-keys"))]
compile_error!("enable one of the `ulid-keys` and `uuid-keys` features, not both");

/// The key of a slugged model as `slug_history.sluggable_id` stores it: an integer, or a UUID /
/// ULID with the `uuid-keys` / `ulid-keys` feature (`SLUGGABLE_KEY_TYPE`). A model's field types
/// can't follow runtime config, so the build picks it.
#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
pub type HistoryId = i64;
/// The key of a slugged model (the `uuid-keys` feature).
#[cfg(feature = "uuid-keys")]
pub type HistoryId = laravel::str::Uuid;
/// The key of a slugged model (the `ulid-keys` feature), bound and stored lower case as PHP's
/// `HasUlids` writes it; read in either case.
#[cfg(feature = "ulid-keys")]
pub type HistoryId = laravel::str::Ulid;

/// The history key type this build stores: `bigint`, `uuid` or `ulid` (`SLUGGABLE_KEY_TYPE`).
#[must_use]
pub const fn history_key_type() -> &'static str {
    if cfg!(feature = "ulid-keys") {
        "ulid"
    } else if cfg!(feature = "uuid-keys") {
        "uuid"
    } else {
        "bigint"
    }
}

/// The history id of a model key, or [`SluggableError::UnsupportedKey`] when the key doesn't fit
/// this build's key type. An integer key must be canonical (`"05"` never aliases row 5).
pub(crate) fn history_id<M: Model>(key: &M::Key) -> Result<HistoryId, SluggableError> {
    parse_history_id(&key.to_string()).ok_or_else(|| SluggableError::UnsupportedKey(M::META.morph.to_owned()))
}

#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
fn parse_history_id(key: &str) -> Option<HistoryId> {
    package_toolkit_for_rust_laravel::reference::parse_int_key(key)
}

#[cfg(feature = "uuid-keys")]
fn parse_history_id(key: &str) -> Option<HistoryId> {
    key.parse().ok()
}

// One case only: a mixed-case spelling is another key (`Ulid` itself reads any case).
#[cfg(feature = "ulid-keys")]
fn parse_history_id(key: &str) -> Option<HistoryId> {
    package_toolkit_for_rust_laravel::ulid::parse_one_case(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    #[test]
    fn integer_history_ids_are_canonical() {
        assert_eq!(parse_history_id("5"), Some(5));
        assert_eq!(parse_history_id("05"), None);
        assert_eq!(parse_history_id("0193b6a2-6f1e-7c3a-9d2b-4c5e6f708192"), None);
        assert_eq!(history_key_type(), "bigint");
    }

    #[cfg(feature = "uuid-keys")]
    #[test]
    fn uuid_history_ids() {
        assert!(parse_history_id("0193b6a2-6f1e-7c3a-9d2b-4c5e6f708192").is_some());
        assert!(parse_history_id("5").is_none());
        assert_eq!(history_key_type(), "uuid");
    }

    #[cfg(feature = "ulid-keys")]
    #[test]
    fn ulid_history_ids() {
        let lower = parse_history_id("01HZY3M5Q8V2N4K6R9T0W1X2Y3").map(|id| id.to_string());
        assert_eq!(lower.as_deref(), Some("01hzy3m5q8v2n4k6r9t0w1x2y3"));
        assert_eq!(
            parse_history_id("01hzy3m5q8v2n4k6r9t0w1x2y3").map(|id| id.to_string()),
            lower
        );
        assert!(
            parse_history_id("01HzY3m5q8v2n4k6r9t0w1x2y3").is_none(),
            "mixed case is another key"
        );
        assert!(parse_history_id("5").is_none());
        assert_eq!(history_key_type(), "ulid");
    }
}

//! Small helpers shared by the modules.

use regex::Regex;

/// Compiles a pattern the crate controls.
///
/// Every pattern is a constant or built from a validated separator, so compiling can't fail; a
/// pattern that matches nothing stands in rather than a panic in library code.
pub(crate) fn pattern(source: &str) -> Regex {
    Regex::new(source).unwrap_or_else(|_| nothing())
}

fn nothing() -> Regex {
    // `$^` is a valid pattern on every regex version, so this branch never runs.
    Regex::new("$^").unwrap_or_else(|_| unreachable!("`$^` compiles"))
}

/// `column IN (keys)`, binding integers when every key is one: PostgreSQL won't compare a
/// `bigint` key with text.
pub(crate) fn keys_condition(column: &str, keys: &[String]) -> laravel::db::Condition {
    let numbers: Option<Vec<i64>> = keys.iter().map(|key| key.parse().ok()).collect();
    match numbers {
        Some(numbers) => laravel::db::col(column).is_in(numbers),
        None => laravel::db::col(column).is_in(keys.to_vec()),
    }
}

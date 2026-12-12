//! Small helpers shared by the modules.

use laravel::db::Builder;
use laravel::model::Model;
use regex::Regex;

use crate::SluggableError;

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

/// The next page of `query`: up to `size` rows ordered by key, after the key `after`, which then
/// moves to the page's last key. An empty page ends the walk.
///
/// Keyset pages on the key itself, as PHP's `chunkById` / `lazyById` do: the framework's
/// `chunk_by_id` reads integer keys only, so a UUID, ULID or string-keyed model failed there.
///
/// # Errors
///
/// A failing query, or a cursor that didn't move: Laravel Rust binds a ULID upper case, so
/// lower-case ULIDs (PHP's `HasUlids`) all compare greater and the walk would repeat a page forever.
pub(crate) async fn next_page<M: Model>(
    query: &Builder<M>,
    after: &mut Option<M::Key>,
    size: u64,
) -> Result<Vec<M>, SluggableError> {
    let page = match after.as_ref() {
        Some(last) => query.clone().filter(M::META.key.gt(last.clone())),
        None => query.clone(),
    };
    let rows = page.order_by(M::META.key.asc()).limit(size.max(1)).get().await?;
    let Some(last) = rows.last().map(|row| M::META.key.get(row).clone()) else {
        return Ok(rows);
    };
    if let Some(cursor) = after.as_ref()
        && rows.iter().any(|row| M::META.key.get(row) == cursor)
    {
        return Err(laravel::Error::msg(format!(
            "Paging [{}] stopped: the keys did not move past [{cursor}]. ULID keys must be stored upper case.",
            M::META.table
        ))
        .into());
    }
    *after = Some(last);
    Ok(rows)
}

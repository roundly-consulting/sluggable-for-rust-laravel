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

/// `key IN (keys)`, each key read as the model's own key type, so it binds as the column's type
/// (PostgreSQL won't compare a `bigint` or `uuid` key with text) and a string key such as `007`
/// stays text. A key that isn't one of the model's (`abc` for an integer key) matches no row, as
/// PHP's `whereKey` finds nothing for it.
pub(crate) fn keys_condition<M: Model>(keys: &[String]) -> laravel::db::Condition {
    let parsed: Vec<M::Key> = keys
        .iter()
        .filter_map(|key| {
            serde_json::from_value(serde_json::Value::String(key.clone()))
                .ok()
                .or_else(|| serde_json::from_str(key).ok())
        })
        .collect();
    M::META.key.is_in(parsed)
}

/// The next page of `query`: up to `size` rows ordered by key, after the key `after`, which then
/// moves to the page's last key. An empty page ends the walk.
///
/// Keyset pages on the key itself, as PHP's `chunkById` / `lazyById` do: the framework's
/// `chunk_by_id` reads integer keys only, so a UUID, ULID or string-keyed model failed there.
///
/// # Errors
///
/// A failing query, or a cursor that didn't move: a table that mixes ULID cases (rows written
/// upper case next to `HasUlids`' lower case) doesn't page in time order, and the walk would
/// repeat a page forever.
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
            "Paging [{}] stopped: the keys did not move past [{cursor}]. ULID keys must be stored lower case.",
            M::META.table
        ))
        .into());
    }
    *after = Some(last);
    Ok(rows)
}

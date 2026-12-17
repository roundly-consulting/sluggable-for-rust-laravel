//! The collision retry: a write that hits a slug's unique index runs again with a fresh slug.
//! The PHP twin wraps `performInsert`/`performUpdate`; Laravel Rust has no such seam, so a host
//! wraps the write in [`retrying`].

use std::future::Future;

use crate::SluggableError;
use crate::definition::ResolvedDefinition;
use crate::events::SlugCollisionRetried;
use crate::indexes::{index_name, live_column, locale_column};
use crate::lifecycle::{self, Sluggable};
use crate::state;

/// Runs `write` (a `create!` or `update!` of `M`), and runs it again while it fails on one of
/// `M`'s slug unique indexes, up to the definition's `retries`. The creating/updating hook sees
/// the row that won the race and picks the next free slug; a strict manual slug fails with
/// [`SluggableError::AlreadyTaken`] instead. Each retry dispatches `SlugCollisionRetried`.
///
/// ```ignore
/// let post = sluggable_for_rust_laravel::retrying::<Post, _, _, _>(|| create!(Post { title: "Hello" })).await?;
/// ```
///
/// # Errors
///
/// [`SluggableError::RetriesExhausted`] after the last retry, or the write's own error.
pub async fn retrying<M, T, F, Fut>(mut write: F) -> Result<T, SluggableError>
where
    M: Sluggable,
    F: FnMut() -> Fut,
    Fut: Future<Output = laravel::Result<T>>,
{
    let connection = match M::META.connection {
        Some(name) => laravel::db::connection(name),
        None => laravel::db::default_connection(),
    }?;
    let mut attempt = 0;
    loop {
        // Each attempt runs in its own transaction, a savepoint inside the caller's: a failed
        // statement aborts a whole PostgreSQL transaction, and only the savepoint lets the retry
        // run. Retries probe with locking reads, which see the row that won the race under
        // MySQL's REPEATABLE READ (the PHP twin's `CollisionRetrier`).
        // Boxed so a caller's transaction holding this future stays small (clippy `large_futures`).
        let attempted = if attempt == 0 {
            Box::pin(connection.transaction(async |_| write().await)).await
        } else {
            Box::pin(state::locking(connection.transaction(async |_| write().await))).await
        };
        let error = match attempted {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        if !state::is_generation_enabled() || !laravel::db::is_unique_violation(&error) {
            return Err(error.into());
        }
        let definitions = lifecycle::definitions::<M>()?;
        let locales = lifecycle::locales().await.supported();
        let Some(definition) = matching::<M>(&message(&error), &definitions, &locales) else {
            return Err(error.into());
        };
        if definition.retries == 0 {
            return Err(error.into());
        }
        attempt += 1;
        if attempt > definition.retries {
            return Err(SluggableError::RetriesExhausted {
                model: M::META.morph.to_owned(),
                column: definition.column_name().to_owned(),
            });
        }
        laravel::event::dispatch(SlugCollisionRetried {
            model: M::META.morph.to_owned(),
            column: definition.column_name().to_owned(),
            attempt,
        })
        .await?;
    }
}

/// The driver's message, without the duplicate value (it may contain anything).
fn message(error: &laravel::Error) -> String {
    let message = match error
        .downcast_ref::<laravel::db::DatabaseError>()
        .and_then(laravel::db::DatabaseError::as_server_error)
    {
        Some(server) => server.message.clone(),
        None => error.to_string(),
    };
    let message = crate::support::pattern(r"(?s)\)=\(.*?\)( already exists)").replace_all(&message, ")$1");
    crate::support::pattern(r"(?s)Duplicate entry '.*?' for key")
        .replace_all(&message, "Duplicate entry for key")
        .into_owned()
}

/// The unique definition the violation names: the PHP twin's `UniqueViolationMatcher`.
pub(crate) fn matching<'a, M: Sluggable>(
    message: &str,
    definitions: &'a [ResolvedDefinition<M>],
    locales: &[String],
) -> Option<&'a ResolvedDefinition<M>> {
    let table = M::META.table;
    definitions
        .iter()
        .filter(|definition| definition.is_unique())
        .find(|definition| {
            let column = definition.column_name();
            let mut names = vec![
                index_name(table, column, None),
                live_column(column),
                format!("{table}_{column}_unique"),
            ];
            let scope = definition.scope_column_names();
            if !scope.is_empty() {
                names.push(format!("{table}_{}_{column}_unique", scope.join("_")).to_lowercase());
            }
            for locale in locales {
                names.push(index_name(table, column, Some(locale)));
                names.push(locale_column(column, locale));
                names.push(format!("{table}_{column}_{locale}_unique"));
            }
            names.iter().any(|name| message.contains(name.as_str())) || whole_word(message, column)
        })
}

fn whole_word(message: &str, word: &str) -> bool {
    let bytes = message.as_bytes();
    let word_char = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    message.match_indices(word).any(|(start, _)| {
        let end = start + word.len();
        (start == 0 || !word_char(bytes[start - 1])) && bytes.get(end).is_none_or(|byte| !word_char(*byte))
    })
}

#[cfg(test)]
mod tests {
    use super::whole_word;

    #[test]
    fn matches_the_column_as_a_whole_word_only() {
        assert!(whole_word("UNIQUE constraint failed: posts.slug", "slug"));
        assert!(whole_word("Key (slug)=", "slug"));
        assert!(!whole_word("posts.slugs", "slug"));
        assert!(!whole_word("my_slug", "slug"));
    }
}

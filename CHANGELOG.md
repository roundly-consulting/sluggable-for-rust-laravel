# Changelog

All notable changes to `sluggable-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## Unreleased

### Added

- Slug generation byte-identical to `sluggable-for-laravel` (ASCII transliteration, Unicode slugs,
  dictionary, word and length limits, prefixes and suffixes), pinned by PHP-generated goldens.
- Slug definitions per model: string and locale-map columns, global or scoped uniqueness,
  sequential, random and custom collision suffixes, manual-slug policies, update policies, locks,
  soft-delete awareness and locale fallback chains.
- Slug history with redirects to the current slug, events (`SlugChanged`, `SlugCollisionRetried`,
  `SlugsRegenerated`) and the `ValidSlug` / `UniqueSlug` validation rules.
- Regeneration (inline or queued), duplicate detection, unique slug indexes and history pruning,
  with the `sluggable:regenerate`, `sluggable:duplicates`, `sluggable:indexes` and
  `sluggable:prune-history` commands.
- The `LocaleMapValue` seam (the PHP twin's `ProvidesLocaleMaps`): slug and source columns may be
  any locale-map type, such as the translatable twin's `Translations`.
- `ModelSlugs::where_slug`, `where_slug_in`, `where_slug_in_any_locale` (query conditions, `LocaleMatch`) and
  `order_by_slug_preference`, the PHP twin's query scopes.
- Slug history for UUID- and ULID-keyed models: the `uuid-keys` / `ulid-keys` features
  (`SLUGGABLE_KEY_TYPE=uuid|ulid`, `HistoryId`, `history_key_type()`); a key type the build doesn't
  store stops the boot.
- Re-exports of `ModelRef`, `RefKey`, `async_trait` and the enums' `Helpers`.

### Fixed

- `sluggable()` and the database methods of `ModelSlugs` return an error outside a running
  application instead of panicking.
- The key fallback of route binding takes canonical integer keys only: `05` no longer opens row 5.

- `without_generation`, `unlocked` and the regeneration flags are task-local: they no longer leak past a cancelled
  future, into `join!` siblings or into queued jobs.
- `retrying()` works inside a transaction (each attempt in a savepoint) and re-probes with a shared lock.
- `UniqueSlug` scope values bind as the column's type (PostgreSQL integer scopes).
- The route key fallback follows the model's key type (uuid/ulid and string keys).
- Regeneration and the duplicate scan page on the model key itself instead of the framework's
  integer-only `chunk_by_id`, so UUID-, ULID- and string-keyed models work; a cursor that stops
  moving (lower-case ULIDs) ends with an error instead of repeating a page.
- Locale-map slugs transliterate with each locale's language.
- Hook updates and `recompute` keep a suffixed slug whose base is still taken.
- A definition without history neither redirects nor avoids reuse; history caps `max_length` at 255.
- A restore that re-suffixes reports `ChangeReason::Restored`; dry runs leave no recorded reasons behind.
- The moved-slug redirect stays on the app's own origin.
- Locale-map lookups are no longer capped at 100 candidate rows.
- Slug indexes are created on the model's connection.
- A create that leaves a `#[default]` scope column unset no longer probes `column IS NULL`: it
  ignores that column, so two such creates never get the same slug.
- A regeneration limited to keys binds each key as the model's key type: a string key such as
  `007` is found, and UUID keys no longer bind as text on PostgreSQL.

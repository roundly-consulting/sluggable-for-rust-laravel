# Changelog

All notable changes to `sluggable-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## 0.2.0 - 2026-12-17

### Changed

- Builds on Laravel Rust 0.4 (`laravel-rust = "0.4"`), `package-toolkit-for-rust-laravel` 0.2 and
  `enums-for-rust-laravel` 0.2.
- **Breaking:** with `ulid-keys`, `HistoryId` is `laravel::str::Ulid` (the toolkit's `LowerUlid` is
  gone). It still binds, stores and serializes lower case; a mixed-case model key is still refused
  (`UnsupportedKey`).
- `retrying` boxes each attempt, so a host transaction that awaits it stays under clippy's
  `large_futures` limit.

## 0.1.0 - 2026-12-16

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
- `SlugLocales::accepts` (default: every locale): a locale source may refuse a locale-map slug locale; the
  write then fails with `SluggableError::UnsupportedLocale`. Translatable's strict locales use it.

### Changed

- Builds on Laravel Rust 0.3 (`laravel-rust = "0.3"`); migrations take 0.3's `Transaction`.
- Long index names are shortened with a built-in CRC-32 (PHP's `crc32()`); the `crc` dependency is gone,
  as Laravel Rust 0.3 no longer ships it.
- With `ulid-keys`, `HistoryId` is the toolkit's `LowerUlid`: `slug_history.sluggable_id` is bound and
  stored lower case, as PHP's `HasUlids` writes it, and the keyset walks (regenerate, duplicates) page
  through rows PHP wrote. A history lookup matches a model key read in either case.
- `Sluggable` builds on the toolkit's `SoftDeletable` (re-exported): every slugged model adds
  `impl SoftDeletable for Post {}` (breaking), and one with `const DELETED_AT` hides its trashed rows from
  `find_by_slug`, route binding (key fallback included) and `find_in_history`, as PHP's `SoftDeletes` scope
  does, without naming the column on each definition. `FindBySlug` / `ResolveSlugFromHistory` take an
  `M: SoftDeletable`.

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
- A slug generated by a collision retry is reported as `ChangeReason::CollisionRetry` (it read
  `Generated`).
- Duplicate findings carry their scope values as JSON (`SlugDuplicate.scope` is
  `Vec<(String, serde_json::Value)>`), so `sluggable:duplicates` prints `{"team_id":5}`, not
  `{"team_id":"Some(5)"}`. Scope columns need `Serialize` values.
- The `max_length` room check measures a fixed prefix/suffix by its slugged length and skips an
  empty one, as PHP does: a prefix that slugs longer than its text is refused at once instead of
  failing every create.
- The moved-slug redirect replaces the matched route's parameter, so `/blog/{post}` redirects
  `/blog/blog` and `page-{post}` keeps its prefix (both were 404s).

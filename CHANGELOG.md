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

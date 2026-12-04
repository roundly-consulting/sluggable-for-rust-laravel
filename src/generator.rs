//! Making a slug and making it unique: the PHP twin's `SlugGenerator`, `SourceResolver` and
//! `UniquenessChecker`.

use laravel::db::{Builder, Condition, Driver};
use laravel::model::{Changes, Model};
use package_toolkit_for_rust_laravel::database::query;

use crate::SluggableError;
use crate::definition::{ResolvedDefinition, SlugColumn, SourceValue, Targets, valid_locales};
use crate::enums::{LocaleUniqueness, SuffixStrategy, TargetLocales, Uniqueness};
use crate::locales::SlugLocales;
use crate::models::SlugHistory;
use crate::row::{LocaleMap, SlugRow};
use crate::slugger;

/// What a slug is built from: the slugged body, and whether the definition's affixes go
/// around it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Seed {
    pub(crate) body: String,
    pub(crate) with_affixes: bool,
}

/// Where uniqueness is probed: the row's scope, the row itself (excluded), and the slugs other
/// locales of the row already claim.
pub(crate) struct Probe<'a, M: Model> {
    pub(crate) row: SlugRow<'a, M>,
    pub(crate) ignore: Option<M::Key>,
    pub(crate) claimed: Vec<String>,
    pub(crate) locales: Vec<String>,
    /// Scope values given outright (a validation rule's), by scope column; they win over the row's.
    pub(crate) scope_values: Vec<(String, Condition)>,
}

/// The joined source text for `locale`.
pub(crate) fn source_text<M>(
    row: &SlugRow<'_, M>,
    definition: &ResolvedDefinition<M>,
    locale: Option<&str>,
    locales: &dyn SlugLocales,
) -> String {
    let mut parts = Vec::new();
    for source in &definition.sources {
        let value = match (source.read)(row, locale) {
            SourceValue::Text(text) => text.unwrap_or_default(),
            SourceValue::Map(map) => pick(&map, definition, locale, locales),
        };
        let value = slugger::php_trim(&value);
        if !value.is_empty() {
            parts.push(value.to_owned());
        }
    }
    parts.join(" ")
}

fn pick<M>(
    map: &LocaleMap,
    definition: &ResolvedDefinition<M>,
    locale: Option<&str>,
    locales: &dyn SlugLocales,
) -> String {
    if map.is_empty() {
        return String::new();
    }
    let fallback = definition.fallback_locale_for(locales);
    let preferred: Vec<Option<String>> = match locale {
        Some(locale) => vec![Some(locale.to_owned()), fallback],
        None => vec![definition.source_locale.clone(), fallback, Some(locales.current())],
    };
    preferred
        .into_iter()
        .flatten()
        .find_map(|candidate| map.get(&candidate).cloned())
        .or_else(|| map.values().next().cloned())
        .unwrap_or_default()
}

/// Whether a source of the definition changed in this update (a computed source always counts
/// as changed).
pub(crate) fn sources_changed<M>(
    definition: &ResolvedDefinition<M>,
    model: &M,
    changes: &Changes<M>,
    locale: Option<&str>,
) -> bool {
    definition.sources.iter().any(|source| {
        if source.column.is_none() {
            return true;
        }
        let before = (source.read)(&SlugRow::Original(changes), locale);
        let after = (source.read)(&SlugRow::Model(model), locale);
        match (before, after, locale) {
            (SourceValue::Map(before), SourceValue::Map(after), Some(locale)) => {
                before.get(locale) != after.get(locale)
            }
            (before, after, _) => before != after,
        }
    })
}

/// The locales a locale-map slug is generated for.
pub(crate) fn target_locales<M>(
    row: &SlugRow<'_, M>,
    definition: &ResolvedDefinition<M>,
    locales: &dyn SlugLocales,
) -> Result<Vec<String>, SluggableError> {
    let targets = match &definition.locales {
        Targets::Computed(compute) => compute(row),
        Targets::Fixed(fixed) => fixed.clone(),
        Targets::Policy(TargetLocales::Supported) => locales.supported(),
        Targets::Policy(TargetLocales::Current) => vec![locales.current()],
        Targets::Policy(TargetLocales::Source) => source_locales(row, definition, locales),
    };
    let mut distinct: Vec<String> = Vec::new();
    for target in targets {
        let target = crate::locales::locale_identifier(&target)?;
        if !distinct.contains(&target) {
            distinct.push(target);
        }
    }
    let resolvable = definition.resolvable_locales(locales, None);
    let kept: Vec<String> = distinct
        .into_iter()
        .filter(|locale| resolvable.contains(locale))
        .collect();
    if kept.is_empty() && matches!(definition.locales, Targets::Policy(TargetLocales::Source)) {
        return Ok(vec![locales.current()]);
    }
    Ok(kept)
}

fn source_locales<M>(
    row: &SlugRow<'_, M>,
    definition: &ResolvedDefinition<M>,
    locales: &dyn SlugLocales,
) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for source in definition.sources.iter().filter(|source| source.column.is_some()) {
        if let SourceValue::Map(map) = (source.read)(row, None) {
            for locale in valid_locales(map.into_keys()) {
                if !found.contains(&locale) {
                    found.push(locale);
                }
            }
        }
    }
    if found.is_empty() {
        vec![locales.current()]
    } else {
        found
    }
}

/// The slugged sources for `locale`.
pub(crate) fn body<M>(
    row: &SlugRow<'_, M>,
    definition: &ResolvedDefinition<M>,
    locale: Option<&str>,
    locales: &dyn SlugLocales,
) -> Result<String, SluggableError> {
    slugger::slugify(
        &source_text(row, definition, locale, locales),
        &definition.format,
        definition.language_for(locale).as_deref(),
        locale,
    )
}

/// The seed with its affixes and an optional collision suffix.
pub(crate) fn compose<M>(
    row: &SlugRow<'_, M>,
    definition: &ResolvedDefinition<M>,
    locale: Option<&str>,
    seed: &Seed,
    collision: Option<&str>,
) -> Result<String, SluggableError> {
    if !seed.with_affixes {
        return slugger::compose(&seed.body, &definition.format, "", "", collision);
    }
    let (prefix, suffix) = definition.affixes(row, locale);
    slugger::compose(&seed.body, &definition.format, &prefix, &suffix, collision)
}

/// The probe context of `row`.
pub(crate) fn probe<'a, M: Model>(
    row: SlugRow<'a, M>,
    ignore: Option<M::Key>,
    definition: &ResolvedDefinition<M>,
    locale: Option<&str>,
    map: &LocaleMap,
    locales: &dyn SlugLocales,
) -> Probe<'a, M> {
    let mut claimed = Vec::new();
    let mut probe_locales = Vec::new();
    if definition.locale_uniqueness == LocaleUniqueness::AcrossLocales && definition.is_localized() {
        claimed = map
            .iter()
            .filter(|(key, _)| Some(key.as_str()) != locale)
            .map(|(_, value)| value.clone())
            .collect();
        for candidate in locales
            .supported()
            .into_iter()
            .chain(valid_locales(map.keys().cloned()))
        {
            if !probe_locales.contains(&candidate) {
                probe_locales.push(candidate);
            }
        }
    }
    Probe {
        row,
        ignore,
        claimed,
        locales: probe_locales,
        scope_values: Vec::new(),
    }
}

/// The first free slug for the seed: the base, then sequential suffixes in batches, then random
/// ones.
pub(crate) async fn unique<M: Model>(
    probe: &Probe<'_, M>,
    definition: &ResolvedDefinition<M>,
    locale: Option<&str>,
    seed: &Seed,
) -> Result<String, SluggableError> {
    let base = compose(&probe.row, definition, locale, seed, None)?;
    if !is_taken(probe, definition, locale, &base).await? {
        return Ok(base);
    }

    if definition.suffix_strategy != SuffixStrategy::Random {
        let mut attempt = 1;
        while attempt <= definition.sequential_probes {
            let last = (attempt + definition.probe_batch - 1).min(definition.sequential_probes);
            let mut batch = Vec::new();
            for index in attempt..=last {
                let suffix = slugger::collision_suffix(definition.suffix_for(&base, index), &definition.format)?;
                batch.push(compose(&probe.row, definition, locale, seed, Some(&suffix))?);
            }
            let taken = taken(probe, definition, locale, &batch).await?;
            if let Some(free) = batch.into_iter().find(|candidate| !taken.contains(candidate)) {
                return Ok(free);
            }
            attempt += definition.probe_batch;
        }
    }

    for _ in 0..definition.random_attempts {
        let suffix = slugger::random(definition.random_length, definition.format.lowercase);
        let candidate = compose(&probe.row, definition, locale, seed, Some(&suffix))?;
        if !is_taken(probe, definition, locale, &candidate).await? {
            return Ok(candidate);
        }
    }

    Err(SluggableError::Exhausted {
        model: M::META.morph.to_owned(),
        column: definition.column_name().to_owned(),
        locale: locale.map(str::to_owned),
    })
}

/// Whether `candidate` is taken.
pub(crate) async fn is_taken<M: Model>(
    probe: &Probe<'_, M>,
    definition: &ResolvedDefinition<M>,
    locale: Option<&str>,
    candidate: &str,
) -> Result<bool, SluggableError> {
    Ok(!taken(probe, definition, locale, &[candidate.to_owned()])
        .await?
        .is_empty())
}

/// The candidates that are taken: reserved, claimed by another locale, used by another row, or
/// (with `avoid_historical_slugs`) in another row's history.
pub(crate) async fn taken<M: Model>(
    probe: &Probe<'_, M>,
    definition: &ResolvedDefinition<M>,
    locale: Option<&str>,
    candidates: &[String],
) -> Result<Vec<String>, SluggableError> {
    let mut taken = Vec::new();
    let mut remaining = Vec::new();
    for candidate in candidates {
        if remaining.contains(candidate) || taken.contains(candidate) {
            continue;
        }
        if slugger::is_reserved(candidate, &definition.format) || probe.claimed.contains(candidate) {
            taken.push(candidate.clone());
        } else {
            remaining.push(candidate.clone());
        }
    }
    if !remaining.is_empty() && definition.is_unique() {
        taken.extend(existing(probe, definition, locale, &remaining).await?);
    }
    if !remaining.is_empty() && definition.avoid_historical {
        taken.extend(historical(probe, definition, locale, &remaining).await?);
    }
    Ok(candidates
        .iter()
        .filter(|candidate| taken.contains(candidate))
        .cloned()
        .collect())
}

fn scoped<M: Model>(probe: &Probe<'_, M>, definition: &ResolvedDefinition<M>) -> Builder<M> {
    let mut builder = query::<M>();
    for scope in &definition.scope_columns {
        let given = probe.scope_values.iter().find(|(name, _)| name == scope.name());
        builder = builder.filter(given.map_or_else(|| scope.condition(&probe.row), |(_, condition)| condition.clone()));
    }
    if let Some(scope) = &definition.scope {
        builder = builder.filter(scope(&probe.row));
    }
    builder
}

fn base_query<M: Model>(probe: &Probe<'_, M>, definition: &ResolvedDefinition<M>) -> Builder<M> {
    let mut builder = scoped(probe, definition);
    if !definition.include_trashed
        && let Some(trashed) = definition.trashed
    {
        builder = builder.filter(trashed.is_null());
    }
    if let Some(key) = &probe.ignore {
        builder = builder.filter(M::META.key.ne(key.clone()));
    }
    if crate::state::is_locking() {
        builder = builder.shared_lock();
    }
    builder
}

async fn existing<M: Model>(
    probe: &Probe<'_, M>,
    definition: &ResolvedDefinition<M>,
    locale: Option<&str>,
    candidates: &[String],
) -> Result<Vec<String>, SluggableError> {
    let builder = base_query(probe, definition);
    let loosely = compares_loosely::<M>();
    let found: Vec<String> = match definition.column.clone() {
        SlugColumn::Text(column) => builder.filter(column.is_in(candidates.to_vec())).pluck(column).await?,
        SlugColumn::Nullable(column) => builder
            .filter(column.is_in(candidates.to_vec()))
            .pluck(column)
            .await?
            .into_iter()
            .flatten()
            .collect(),
        map_column => {
            let probe_locales: Vec<String> =
                if definition.locale_uniqueness == LocaleUniqueness::AcrossLocales || locale.is_none() {
                    let mut all = probe.locales.clone();
                    all.extend(locale.map(str::to_owned));
                    all.dedup();
                    all
                } else {
                    locale.map(str::to_owned).into_iter().collect()
                };
            let maps = map_query(builder, &map_column, &probe_locales, candidates).await?;
            let mut found = Vec::new();
            for map in maps {
                for probe_locale in &probe_locales {
                    found.extend(map.get(probe_locale).cloned());
                }
            }
            return Ok(matching(candidates, &found, false));
        }
    };
    Ok(matching(candidates, &found, loosely))
}

async fn map_query<M: Model>(
    builder: Builder<M>,
    column: &SlugColumn<M>,
    locales: &[String],
    candidates: &[String],
) -> Result<Vec<LocaleMap>, SluggableError> {
    let condition = |path: laravel::db::Expr| path.is_in(candidates.to_vec());
    let any = |paths: Vec<laravel::db::Expr>| -> Option<Condition> {
        paths.into_iter().map(condition).reduce(|left, right| left | right)
    };
    Ok(match *column {
        SlugColumn::Map(column) => {
            let Some(filter) = any(locales.iter().map(|locale| column.path(locale)).collect()) else {
                return Ok(Vec::new());
            };
            builder
                .filter(filter)
                .pluck(column)
                .await?
                .into_iter()
                .map(|map| map.0)
                .collect()
        }
        SlugColumn::NullableMap(column) => {
            let Some(filter) = any(locales.iter().map(|locale| column.path(locale)).collect()) else {
                return Ok(Vec::new());
            };
            builder
                .filter(filter)
                .pluck(column)
                .await?
                .into_iter()
                .flatten()
                .map(|map| map.0)
                .collect()
        }
        SlugColumn::Text(_) | SlugColumn::Nullable(_) => Vec::new(),
    })
}

async fn historical<M: Model>(
    probe: &Probe<'_, M>,
    definition: &ResolvedDefinition<M>,
    locale: Option<&str>,
    candidates: &[String],
) -> Result<Vec<String>, SluggableError> {
    let mut entries = SlugHistory::query()
        .filter(SlugHistory::sluggable_type.eq(M::META.morph))
        .filter(SlugHistory::column.eq(definition.column_name()))
        .filter(SlugHistory::locale.eq(locale.unwrap_or_default()))
        .filter(SlugHistory::slug.is_in(candidates.to_vec()))
        .filter(SlugHistory::deleted_at.is_null());
    if let Some(key) = &probe.ignore {
        entries = entries.filter(SlugHistory::sluggable_id.ne(crate::models::history_id::<M>(key)?));
    }
    let retired = entries.get().await?;
    if definition.uniqueness != Uniqueness::Scoped {
        return Ok(retired.into_iter().map(|entry| entry.slug).collect());
    }
    if retired.is_empty() {
        return Ok(Vec::new());
    }
    let owners: Vec<String> = scoped(probe, definition)
        .filter(
            laravel::db::col(M::META.key.name())
                .is_in(retired.iter().map(|entry| entry.sluggable_id).collect::<Vec<_>>()),
        )
        .pluck(M::META.key)
        .await?
        .into_iter()
        .map(|key| key.to_string())
        .collect();
    Ok(retired
        .into_iter()
        .filter(|entry| owners.contains(&entry.sluggable_id.to_string()))
        .map(|entry| entry.slug)
        .collect())
}

fn matching(candidates: &[String], found: &[String], loosely: bool) -> Vec<String> {
    if found.is_empty() {
        return Vec::new();
    }
    let found: Vec<String> = found.iter().map(|value| comparable(value, loosely)).collect();
    candidates
        .iter()
        .filter(|candidate| found.contains(&comparable(candidate, loosely)))
        .cloned()
        .collect()
}

/// MySQL and MariaDB compare strings case- and accent-insensitively.
pub(crate) fn compares_loosely<M: Model>() -> bool {
    let connection = match M::META.connection {
        Some(name) => laravel::db::connection(name),
        None => laravel::db::default_connection(),
    };
    connection.is_ok_and(|connection| matches!(connection.driver(), Driver::MySql | Driver::MariaDb))
}

fn comparable(value: &str, loosely: bool) -> String {
    if loosely {
        crate::ascii::to_ascii(value, "en").to_lowercase()
    } else {
        value.to_owned()
    }
}

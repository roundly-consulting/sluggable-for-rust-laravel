use laravel::model::Model;

use crate::SluggableError;
use crate::data::{GenerateSlugsRequest, GenerationTrigger, SlugChange, SlugGeneration, SlugValue};
use crate::definition::ResolvedDefinition;
use crate::enums::{ChangeReason, EmptySourcePolicy, ManualSlugPolicy, RegenerationMode, UpdatePolicy};
use crate::generator::{self, Probe, Seed};
use crate::locales::{SlugLocales, is_locale, locale_identifier};
use crate::row::{LocaleMap, SlugRow};
use crate::slugger;
use crate::state;

/// Decides every slug of a row: generate, keep, normalise a manual slug, re-suffix a restored
/// one. The PHP twin's `GenerateSlugsAction`, run by the model hooks and by regeneration.
#[derive(Debug, Clone, Copy, Default)]
pub struct GenerateSlugs;

struct Slot<'s> {
    locale: Option<&'s str>,
    current: Option<String>,
    previous: Option<String>,
    manual: bool,
    is_target: bool,
}

impl GenerateSlugs {
    /// The action.
    pub const fn new() -> Self {
        Self
    }

    /// Runs the definitions over the request's row.
    ///
    /// # Errors
    ///
    /// A [`SluggableError`] for a locked or invalid manual slug, an empty source with the fail
    /// policy, exhausted probing, or a failing query.
    pub async fn execute<M: Model>(
        &self,
        definitions: &[ResolvedDefinition<M>],
        request: &GenerateSlugsRequest<'_, M>,
        locales: &dyn SlugLocales,
    ) -> Result<SlugGeneration, SluggableError> {
        let mut generation = SlugGeneration::default();
        for definition in definitions {
            if request
                .columns
                .as_ref()
                .is_some_and(|columns| !columns.iter().any(|column| column == definition.column_name()))
            {
                continue;
            }
            if definition.should_skip(&request.row) {
                continue;
            }
            if definition.is_localized() {
                self.locale_map(request, definition, locales, &mut generation).await?;
            } else {
                self.string(request, definition, locales, &mut generation).await?;
            }
        }
        Ok(generation)
    }

    async fn string<M: Model>(
        &self,
        request: &GenerateSlugsRequest<'_, M>,
        definition: &ResolvedDefinition<M>,
        locales: &dyn SlugLocales,
        generation: &mut SlugGeneration,
    ) -> Result<(), SluggableError> {
        let current = definition.column.text(&request.row);
        let previous = request
            .changes
            .and_then(|changes| definition.column.text(&SlugRow::Original(changes)));
        let previous = if request.key.is_some() && request.changes.is_none() {
            current.clone()
        } else {
            previous
        };
        let manual = current.is_some()
            && !is_written(request, definition, None, current.as_ref())
            && match request.trigger {
                GenerationTrigger::Creating => true,
                GenerationTrigger::Restoring | GenerationTrigger::Manual | GenerationTrigger::Command => false,
                GenerationTrigger::Updating => current != previous,
            };
        let slot = Slot {
            locale: None,
            current: current.clone(),
            previous,
            manual,
            is_target: true,
        };
        match self
            .decide(request, definition, slot, &LocaleMap::new(), locales, generation)
            .await?
        {
            Decision::Clear => generation
                .writes
                .push((definition.column_name(), SlugValue::Text(None))),
            Decision::Set(value) if Some(&value) != current.as_ref() => {
                generation
                    .writes
                    .push((definition.column_name(), SlugValue::Text(Some(value))));
            }
            Decision::Set(_) | Decision::Keep => {}
        }
        Ok(())
    }

    async fn locale_map<M: Model>(
        &self,
        request: &GenerateSlugsRequest<'_, M>,
        definition: &ResolvedDefinition<M>,
        locales: &dyn SlugLocales,
        generation: &mut SlugGeneration,
    ) -> Result<(), SluggableError> {
        let current = definition.column.map(&request.row);
        let original = match request.changes {
            Some(changes) => definition.column.map(&SlugRow::Original(changes)),
            None if request.key.is_some() => current.clone(),
            None => LocaleMap::new(),
        };
        let targets = match (&request.locales, request.trigger) {
            (Some(requested), _) => requested
                .iter()
                .map(|locale| locale_identifier(locale))
                .collect::<Result<_, _>>()?,
            (None, GenerationTrigger::Restoring) => Vec::new(),
            (None, _) => generator::target_locales(&request.row, definition, locales)?,
        };
        let mut all = targets.clone();
        if request.locales.is_none() {
            for locale in current.keys().filter(|locale| is_locale(locale)) {
                if !all.contains(locale) {
                    all.push(locale.clone());
                }
            }
        }

        let mut map = current.clone();
        for locale in &all {
            let value = current.get(locale).cloned();
            let previous = original.get(locale).cloned();
            let manual = value.is_some()
                && !is_written(request, definition, Some(locale), value.as_ref())
                && request.trigger != GenerationTrigger::Restoring
                && (request.trigger == GenerationTrigger::Creating
                    || (request.trigger == GenerationTrigger::Updating && value != previous));
            let slot = Slot {
                locale: Some(locale),
                current: value,
                previous,
                manual,
                is_target: targets.contains(locale),
            };
            match self
                .decide(request, definition, slot, &map.clone(), locales, generation)
                .await?
            {
                Decision::Clear => {
                    map.remove(locale);
                }
                Decision::Set(value) => {
                    map.insert(locale.clone(), value);
                }
                Decision::Keep => {}
            }
        }
        if map != current {
            if let Some(locale) = map.keys().find(|locale| !locales.accepts(locale)) {
                return Err(SluggableError::UnsupportedLocale {
                    model: M::META.morph.to_owned(),
                    column: definition.column_name().to_owned(),
                    locale: locale.clone(),
                });
            }
            generation.writes.push((definition.column_name(), SlugValue::Map(map)));
        }
        Ok(())
    }

    async fn decide<M: Model>(
        &self,
        request: &GenerateSlugsRequest<'_, M>,
        definition: &ResolvedDefinition<M>,
        slot: Slot<'_>,
        map: &LocaleMap,
        locales: &dyn SlugLocales,
        generation: &mut SlugGeneration,
    ) -> Result<Decision, SluggableError> {
        let locked =
            request.key.is_some() && !request.force && !state::is_unlocked() && definition.is_locked_for(&request.row);

        if slot.manual
            && let Some(current) = slot.current.clone()
        {
            if locked {
                return Err(SluggableError::Locked {
                    model: M::META.morph.to_owned(),
                    column: definition.column_name().to_owned(),
                    locale: slot.locale.map(str::to_owned),
                });
            }
            let probe = Self::probe(request, definition, slot.locale, map, locales);
            if let Some(seed) = self.manual_seed(&probe, definition, slot.locale, &current).await? {
                let value = if definition.manual == ManualSlugPolicy::Strict {
                    current
                } else {
                    generator::unique(&probe, definition, slot.locale, &seed).await?
                };
                return Ok(Decision::Set(record::<M>(
                    request,
                    definition,
                    &slot,
                    value,
                    ChangeReason::Manual,
                    generation,
                )));
            }
            let slot = Slot { current: None, ..slot };
            return Ok(
                match self
                    .automatic(request, definition, slot, locked, map, locales, generation)
                    .await?
                {
                    Some(value) => Decision::Set(value),
                    None => Decision::Clear,
                },
            );
        }

        Ok(
            match self
                .automatic(request, definition, slot, locked, map, locales, generation)
                .await?
            {
                Some(value) => Decision::Set(value),
                None => Decision::Keep,
            },
        )
    }

    #[allow(clippy::too_many_arguments)] // Mirrors the PHP twin's `automatic()`, one value per decision input.
    async fn automatic<M: Model>(
        &self,
        request: &GenerateSlugsRequest<'_, M>,
        definition: &ResolvedDefinition<M>,
        slot: Slot<'_>,
        locked: bool,
        map: &LocaleMap,
        locales: &dyn SlugLocales,
        generation: &mut SlugGeneration,
    ) -> Result<Option<String>, SluggableError> {
        if locked
            || !slot.is_target
            || !Self::needs_generation(request, definition, slot.locale, slot.current.as_deref())
        {
            return if locked {
                Ok(None)
            } else {
                self.verify_existing(request, definition, slot, map, locales, generation)
                    .await
            };
        }

        let body = generator::body(&request.row, definition, slot.locale, locales)?;
        let seed = if body.is_empty() {
            if slot.current.is_some() {
                return self
                    .verify_existing(request, definition, slot, map, locales, generation)
                    .await;
            }
            match definition.empty_source {
                EmptySourcePolicy::Skip => return Ok(None),
                EmptySourcePolicy::Fail => {
                    return Err(SluggableError::EmptySource {
                        model: M::META.morph.to_owned(),
                        column: definition.column_name().to_owned(),
                        locale: slot.locale.map(str::to_owned),
                    });
                }
                EmptySourcePolicy::Random => Seed {
                    body: slugger::random(definition.random_length, definition.format.lowercase),
                    with_affixes: true,
                },
            }
        } else {
            Seed {
                body,
                with_affixes: true,
            }
        };

        if let Some(current) = slot.current.as_deref()
            && request.mode != Some(RegenerationMode::All)
        {
            let base = generator::compose(&request.row, definition, slot.locale, &seed, None)?;
            if current == base
                || self
                    .keeps_suffixed(request, definition, slot.locale, current, &base, map, locales)
                    .await?
            {
                return self
                    .verify_existing(request, definition, slot, map, locales, generation)
                    .await;
            }
        }

        let probe = Self::probe(request, definition, slot.locale, map, locales);
        let value = generator::unique(&probe, definition, slot.locale, &seed).await?;
        // A collision retry's write generates again (PHP's `CollisionRetrier` re-suffixes).
        let reason = if crate::state::is_locking() {
            ChangeReason::CollisionRetry
        } else if slot.current.is_none() {
            ChangeReason::Generated
        } else {
            ChangeReason::Regenerated
        };
        Ok(Some(record::<M>(request, definition, &slot, value, reason, generation)))
    }

    #[allow(clippy::too_many_arguments)] // Mirrors the PHP twin's `keepsSuffixed()`.
    async fn keeps_suffixed<M: Model>(
        &self,
        request: &GenerateSlugsRequest<'_, M>,
        definition: &ResolvedDefinition<M>,
        locale: Option<&str>,
        current: &str,
        base: &str,
        map: &LocaleMap,
        locales: &dyn SlugLocales,
    ) -> Result<bool, SluggableError> {
        if !definition.suffix_pattern(base).is_match(current) {
            return Ok(false);
        }
        if let Some(changes) = request.changes {
            let original = SlugRow::Original(changes);
            let seed = Seed {
                body: generator::body(&original, definition, locale, locales)?,
                with_affixes: true,
            };
            if generator::compose(&original, definition, locale, &seed, None)? != base {
                return Ok(false);
            }
        }
        if !matches!(request.trigger, GenerationTrigger::Manual | GenerationTrigger::Command) {
            return Ok(true);
        }
        let probe = Self::probe(request, definition, locale, map, locales);
        generator::is_taken(&probe, definition, locale, base).await
    }

    fn needs_generation<M: Model>(
        request: &GenerateSlugsRequest<'_, M>,
        definition: &ResolvedDefinition<M>,
        locale: Option<&str>,
        current: Option<&str>,
    ) -> bool {
        match request.trigger {
            GenerationTrigger::Creating => definition.on_create && current.is_none(),
            GenerationTrigger::Restoring => false,
            GenerationTrigger::Updating => match definition.on_update {
                UpdatePolicy::Never => false,
                UpdatePolicy::IfEmpty => current.is_none(),
                UpdatePolicy::WhenSourceChanges => {
                    current.is_none()
                        || match (request.changes, &request.row) {
                            (Some(changes), SlugRow::Model(model)) => {
                                generator::sources_changed(definition, model, changes, locale)
                            }
                            _ => true,
                        }
                }
                UpdatePolicy::Always => true,
            },
            GenerationTrigger::Manual | GenerationTrigger::Command => {
                request.mode != Some(RegenerationMode::Missing) || current.is_none()
            }
        }
    }

    async fn verify_existing<M: Model>(
        &self,
        request: &GenerateSlugsRequest<'_, M>,
        definition: &ResolvedDefinition<M>,
        slot: Slot<'_>,
        map: &LocaleMap,
        locales: &dyn SlugLocales,
        generation: &mut SlugGeneration,
    ) -> Result<Option<String>, SluggableError> {
        let Some(current) = slot.current.clone() else {
            return Ok(None);
        };
        if !definition.is_unique() || request.key.is_none() {
            return Ok(None);
        }
        let restoring = request.trigger == GenerationTrigger::Restoring && !definition.include_trashed;
        let rescoped = request.trigger == GenerationTrigger::Updating
            && request
                .changes
                .is_some_and(|changes| definition.scope_columns.iter().any(|scope| scope.changed(changes)));
        if !restoring && !rescoped {
            return Ok(None);
        }
        let probe = Self::probe(request, definition, slot.locale, map, locales);
        if !generator::is_taken(&probe, definition, slot.locale, &current).await? {
            return Ok(None);
        }
        if definition.manual == ManualSlugPolicy::Strict {
            return Err(SluggableError::AlreadyTaken {
                model: M::META.morph.to_owned(),
                column: definition.column_name().to_owned(),
                locale: slot.locale.map(str::to_owned),
                value: current,
            });
        }
        let seed = Self::unrecorded_seed(&request.row, definition, slot.locale, &current, locales)?;
        let value = generator::unique(&probe, definition, slot.locale, &seed).await?;
        let reason = if restoring {
            ChangeReason::Restored
        } else {
            ChangeReason::Regenerated
        };
        Ok(Some(record::<M>(request, definition, &slot, value, reason, generation)))
    }

    fn unrecorded_seed<M: Model>(
        row: &SlugRow<'_, M>,
        definition: &ResolvedDefinition<M>,
        locale: Option<&str>,
        current: &str,
        locales: &dyn SlugLocales,
    ) -> Result<Seed, SluggableError> {
        let body = generator::body(row, definition, locale, locales)?;
        if !body.is_empty() {
            let seed = Seed {
                body,
                with_affixes: true,
            };
            if definition
                .suffix_pattern(&generator::compose(row, definition, locale, &seed, None)?)
                .is_match(current)
            {
                return Ok(seed);
            }
        }
        Ok(Seed {
            body: current.to_owned(),
            with_affixes: false,
        })
    }

    async fn manual_seed<M: Model>(
        &self,
        probe: &Probe<'_, M>,
        definition: &ResolvedDefinition<M>,
        locale: Option<&str>,
        value: &str,
    ) -> Result<Option<Seed>, SluggableError> {
        let place = || {
            (
                M::META.morph.to_owned(),
                definition.column_name().to_owned(),
                locale.map(str::to_owned),
            )
        };
        if definition.manual == ManualSlugPolicy::Normalize {
            let body = slugger::slugify(
                value,
                &definition.format,
                definition.language_for(locale).as_deref(),
                locale,
            )?;
            return Ok((!body.is_empty()).then_some(Seed {
                body,
                with_affixes: false,
            }));
        }
        if !slugger::is_safe_segment(value) {
            let (model, column, locale) = place();
            return Err(SluggableError::UnsafeValue { model, column, locale });
        }
        if definition.manual == ManualSlugPolicy::Strict {
            let length = value.chars().count();
            if length > definition.format.max_length {
                let (model, column, locale) = place();
                return Err(SluggableError::TooLong {
                    model,
                    column,
                    locale,
                    length,
                    max_length: definition.format.max_length,
                });
            }
            if generator::is_taken(probe, definition, locale, value).await? {
                let (model, column, locale) = place();
                return Err(SluggableError::AlreadyTaken {
                    model,
                    column,
                    locale,
                    value: value.to_owned(),
                });
            }
        }
        Ok(Some(Seed {
            body: value.to_owned(),
            with_affixes: false,
        }))
    }

    fn probe<'a, M: Model>(
        request: &GenerateSlugsRequest<'a, M>,
        definition: &ResolvedDefinition<M>,
        locale: Option<&str>,
        map: &LocaleMap,
        locales: &dyn SlugLocales,
    ) -> Probe<'a, M> {
        generator::probe(request.row, request.key.clone(), definition, locale, map, locales)
    }
}

enum Decision {
    Keep,
    Clear,
    Set(String),
}

/// The row's key as the state stores it (`None` for a new row).
fn row_key<M: Model>(request: &GenerateSlugsRequest<'_, M>) -> Option<String> {
    request.key.as_ref().map(ToString::to_string)
}

/// Whether the slot holds a value a generation pass wrote (the package's own, never manual).
fn is_written<M: Model>(
    request: &GenerateSlugsRequest<'_, M>,
    definition: &ResolvedDefinition<M>,
    locale: Option<&str>,
    value: Option<&String>,
) -> bool {
    value.is_some()
        && state::written(
            M::META.morph,
            row_key(request).as_deref(),
            definition.column_name(),
            locale,
        )
        .as_ref()
            == value
}

fn record<M: Model>(
    request: &GenerateSlugsRequest<'_, M>,
    definition: &ResolvedDefinition<M>,
    slot: &Slot<'_>,
    value: String,
    reason: ChangeReason,
    generation: &mut SlugGeneration,
) -> String {
    // Only a value that changes the slot is read back, by the next pass or the row's listener.
    if Some(&value) != slot.current.as_ref() {
        state::remember(
            M::META.morph,
            row_key(request).as_deref(),
            definition.column_name(),
            slot.locale,
            &value,
            reason,
        );
    }
    if Some(&value) != slot.previous.as_ref() {
        generation.changes.push(SlugChange {
            column: definition.column_name().to_owned(),
            locale: slot.locale.map(str::to_owned),
            previous: slot.previous.clone(),
            current: value.clone(),
            reason,
        });
    }
    value
}

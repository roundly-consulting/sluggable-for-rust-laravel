use package_toolkit_for_rust_laravel::database::query;

use crate::SluggableError;
use crate::data::{GenerationTrigger, RegenerateSlugsData, RegeneratedSlug, RegenerationReport, SlugChange};
use crate::events::SlugsRegenerated;
use crate::lifecycle::{self, Sluggable};
use crate::state::{self, Flags};

/// Changes a regeneration report keeps as samples.
const SAMPLES: usize = 20;

/// Backfills or regenerates the slugs of every row: the PHP twin's `RegenerateSlugsAction`.
#[derive(Debug, Clone, Copy, Default)]
pub struct RegenerateSlugs;

impl RegenerateSlugs {
    /// The action.
    pub const fn new() -> Self {
        Self
    }

    /// Runs over every row of `M` (or `data.keys`), in chunks by key.
    ///
    /// # Errors
    ///
    /// [`SluggableError::InvalidDefinition`] for a chunk below 1, a slug error, or a failing
    /// query.
    pub async fn execute<M: Sluggable>(
        &self,
        data: &RegenerateSlugsData,
    ) -> Result<RegenerationReport, SluggableError> {
        if data.chunk < 1 {
            return Err(SluggableError::invalid(format!(
                "The regeneration chunk size must be at least 1, [{}] given.",
                data.chunk
            )));
        }
        let definitions = lifecycle::definitions::<M>()?;
        let locales = lifecycle::locales().await;
        let mut builder = query::<M>();
        if let Some(keys) = &data.keys {
            builder = builder.filter(crate::support::keys_condition(M::META.key.name(), keys));
        }
        let mut report = RegenerationReport::default();
        let size = u64::try_from(data.chunk).unwrap_or(u64::MAX);
        let mut after = None;
        loop {
            let rows = crate::support::next_page(&builder, &mut after, size).await?;
            if rows.is_empty() {
                break;
            }
            for mut model in rows {
                report.scanned += 1;
                let generation = lifecycle::generate_for(
                    &model,
                    None,
                    GenerationTrigger::Command,
                    Some(data.mode),
                    data.force,
                    (!data.columns.is_empty()).then(|| data.columns.clone()),
                    (!data.locales.is_empty()).then(|| data.locales.clone()),
                    &definitions,
                    locales.as_ref(),
                )
                .await?;
                let key = M::META.key.get(&model).to_string();
                if data.dry_run {
                    // Nothing is written, so nothing reads the values back.
                    state::finish(M::META.morph, Some(&key));
                }
                if generation.changes.is_empty() {
                    continue;
                }
                report.changed += 1;
                for change in &generation.changes {
                    if report.samples.len() < SAMPLES {
                        report.samples.push(RegeneratedSlug {
                            key: key.clone(),
                            change: change.clone(),
                        });
                    }
                }
                if data.dry_run {
                    continue;
                }
                let flags = Flags {
                    applying: Some(M::META.morph),
                    unlocked: data.force,
                    silent: data.without_events,
                    force_history: data.with_history,
                };
                state::with_flags(flags, lifecycle::write(&mut model, &definitions, generation.writes)).await?;
            }
        }
        if !data.dry_run {
            laravel::event::dispatch(SlugsRegenerated {
                model: M::META.morph.to_owned(),
                mode: data.mode,
                scanned: report.scanned,
                changed: report.changed,
                dry_run: data.dry_run,
            })
            .await?;
        }
        Ok(report)
    }

    /// Regenerates the slugs of one model in memory and saves it (every slug, locked ones
    /// included only inside `unlocked`).
    ///
    /// # Errors
    ///
    /// A slug error or a failing write.
    pub async fn one<M: Sluggable>(
        &self,
        model: &mut M,
        columns: Option<Vec<String>>,
        locales_filter: Option<Vec<String>>,
    ) -> Result<Vec<SlugChange>, SluggableError> {
        let definitions = lifecycle::definitions::<M>()?;
        let locales = lifecycle::locales().await;
        let generation = lifecycle::generate_for(
            model,
            None,
            GenerationTrigger::Manual,
            None,
            false,
            columns,
            locales_filter,
            &definitions,
            locales.as_ref(),
        )
        .await?;
        if generation.writes.is_empty() {
            return Ok(generation.changes);
        }
        state::with_flags(
            Flags {
                applying: Some(M::META.morph),
                ..Flags::default()
            },
            lifecycle::write(model, &definitions, generation.writes),
        )
        .await?;
        Ok(generation.changes)
    }
}

//! The `sluggable:*` commands. A model is named by its morph name and must be registered with
//! [`observe`](crate::observe).

use laravel::console::{Console, command};

use crate::data::RegenerateSlugsData;
use crate::enums::RegenerationMode;
use crate::jobs::unknown;
use crate::registry::{self, Entry};
use crate::{SluggableApi, SluggableManager};

fn entry(model: &str, console: &mut Console) -> Option<Entry> {
    let found = registry::find(model);
    if found.is_none() {
        console.error(format!(
            "{}. Registered: {}.",
            unknown(model),
            registry::names().join(", ")
        ));
    }
    found
}

/// Backfill missing slugs or regenerate existing ones.
#[command("sluggable:regenerate")]
#[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)] // One parameter per PHP option.
pub async fn regenerate(
    /// The model's morph name.
    model: String,
    /// Only these slug columns.
    #[arg(long)]
    column: Vec<String>,
    /// Only these locales (locale-map slugs).
    #[arg(long)]
    locale: Vec<String>,
    /// `missing` | `stale` | `all`
    #[arg(long, default_value = "missing")]
    mode: String,
    /// Rows per chunk (1-10000).
    #[arg(long, default_value_t = 500)]
    chunk: i64,
    /// Show what would change, write nothing.
    #[arg(long)]
    dry_run: bool,
    /// Record retired slugs in the history table.
    #[arg(long)]
    history: bool,
    /// Do not dispatch `SlugChanged`.
    #[arg(long)]
    without_events: bool,
    /// Dispatch one job per chunk.
    #[arg(long)]
    queue: bool,
    /// Bypass locks, and skip the confirmation for --mode=all.
    #[arg(long)]
    force: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(entry) = entry(&model, console) else {
        return Ok(1);
    };
    let mode = mode.parse::<RegenerationMode>().ok();
    let (Some(mode), Ok(chunk @ 1..=10_000)) = (mode, usize::try_from(chunk)) else {
        console.error("Use --mode=missing|stale|all and a --chunk between 1 and 10000.");
        return Ok(1);
    };
    if mode == RegenerationMode::All
        && !force
        && !dry_run
        && !console
            .confirm("--mode=all rewrites existing slugs (and therefore URLs). Continue?")
            .await?
    {
        console.warn("Aborted.");
        return Ok(1);
    }
    let data = RegenerateSlugsData {
        columns: column,
        locales: locale,
        mode,
        chunk,
        dry_run,
        with_history: history,
        without_events,
        force,
        keys: None,
    };
    if queue && !dry_run {
        let jobs = match (entry.queue)(data).await {
            Ok(jobs) => jobs,
            Err(error) => {
                console.error(error.to_string());
                return Ok(1);
            }
        };
        console.info(format!("Dispatched {jobs} job(s)."));
        return Ok(0);
    }
    let report = match (entry.regenerate)(data).await {
        Ok(report) => report,
        Err(error) => {
            console.error(error.to_string());
            return Ok(1);
        }
    };
    if dry_run && !report.samples.is_empty() {
        console.table(
            ["Key", "Column", "Locale", "Old", "New"],
            report.samples.iter().map(|sample| {
                [
                    sample.key.clone(),
                    sample.change.column.clone(),
                    sample.change.locale.clone().unwrap_or_default(),
                    sample.change.previous.clone().unwrap_or_default(),
                    sample.change.current.clone(),
                ]
            }),
        );
    }
    console.info(format!(
        "{} {} of {} row(s).",
        if dry_run { "Would change" } else { "Changed" },
        report.changed,
        report.scanned
    ));
    Ok(0)
}

/// List slugs a unique index would reject (run before adding one to existing data).
#[command("sluggable:duplicates")]
pub async fn duplicates(
    /// The model's morph name.
    model: String,
    /// Only this slug column.
    #[arg(long)]
    column: Option<String>,
    /// Only this locale.
    #[arg(long)]
    locale: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(entry) = entry(&model, console) else {
        return Ok(1);
    };
    let findings = match (entry.duplicates)(column, locale).await {
        Ok(findings) => findings,
        Err(error) => {
            console.error(error.to_string());
            return Ok(1);
        }
    };
    if findings.is_empty() {
        console.info("No duplicate or over-length slugs found.");
        return Ok(0);
    }
    console.table(
        ["Problem", "Column", "Locale", "Slug", "Scope", "Keys"],
        findings.iter().map(|finding| {
            [
                if finding.over_length { "too long" } else { "duplicate" }.to_owned(),
                finding.column.clone(),
                finding.locale.clone().unwrap_or_default(),
                finding.slug.clone(),
                serde_json::to_string(
                    &finding
                        .scope
                        .iter()
                        .cloned()
                        .collect::<std::collections::BTreeMap<_, _>>(),
                )
                .unwrap_or_default(),
                finding.keys.join(", "),
            ]
        }),
    );
    console.warn(format!("{} problem(s) found.", findings.len()));
    Ok(0)
}

/// Create the engine-native unique indexes a model's slug definitions need.
#[command("sluggable:indexes")]
pub async fn indexes(
    /// The model's morph name.
    model: String,
    /// Only these slug columns.
    #[arg(long)]
    column: Vec<String>,
    /// Print the DDL, execute nothing.
    #[arg(long)]
    dry_run: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(entry) = entry(&model, console) else {
        return Ok(1);
    };
    let columns = (!column.is_empty()).then_some(column);
    let report = match (entry.indexes)(columns, dry_run).await {
        Ok(report) => report,
        Err(error) => {
            console.error(error.to_string());
            return Ok(1);
        }
    };
    for statement in &report.statements {
        console.line(format!("{statement};"));
    }
    for name in &report.skipped {
        console.line(format!("Exists: {name}"));
    }
    console.info(format!(
        "{} {} index(es), {} already present.",
        if dry_run { "Would create" } else { "Created" },
        report.created.len(),
        report.skipped.len()
    ));
    Ok(0)
}

/// Delete slug history entries older than the configured days.
#[command("sluggable:prune-history")]
pub async fn prune_history(console: &mut Console) -> laravel::Result<u8> {
    let pruned = SluggableManager.prune_history().await?;
    console.info(format!(
        "Pruned {pruned} slug history entr{}.",
        if pruned == 1 { "y" } else { "ies" }
    ));
    Ok(0)
}

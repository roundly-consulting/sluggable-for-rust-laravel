//! Slug state, in two parts.
//!
//! - **Flags** (generation paused, locks lifted, events muted, history forced, a regeneration
//!   writing): a task-local scope around the future that raised them. A flag ends with that
//!   future, also when it is dropped (a timeout, a losing `select!` branch); a sibling future of a
//!   `join!` doesn't see it; and it never travels into a queued job, so a job dispatched inside
//!   `without_generation` still generates. The PHP twin keeps them as per-process depth counters.
//! - **Written values**: the value each generation pass wrote, and why, per model row and slug
//!   slot (the PHP twin's `SlugState` entry). They bridge the creating/updating hook and the
//!   model's own `Created`/`Updated` listener, which both run inside the write, through the hidden
//!   context; the listener clears the row's entries again, so a request keeps at most one entry
//!   per slot of a row whose write failed.

use std::collections::BTreeMap;
use std::future::Future;

use laravel::context;
use serde::{Deserialize, Serialize};

use crate::enums::ChangeReason;

const WRITTEN: &str = "sluggable.reasons";

tokio::task_local! {
    static FLAGS: Depths;
}

/// How deep each flag is raised in the running task.
#[derive(Debug, Clone, Copy, Default)]
struct Depths {
    without_generation: u32,
    unlocked: u32,
    silent: u32,
    force_history: u32,
    locking: u32,
    /// The morph name of the model a regeneration is writing.
    applying: Option<&'static str>,
}

fn depths() -> Depths {
    FLAGS.try_with(|depths| *depths).unwrap_or_default()
}

/// Runs `future` with the flags `raise` changes; they drop back when the future ends or is dropped.
async fn raised<F: Future>(raise: impl FnOnce(&mut Depths), future: F) -> F::Output {
    let mut depths = depths();
    raise(&mut depths);
    FLAGS.scope(depths, future).await
}

/// Runs `future` without slug generation.
pub(crate) async fn without_generation<F: Future>(future: F) -> F::Output {
    raised(|depths| depths.without_generation += 1, future).await
}

/// Whether slugs are generated right now.
pub(crate) fn is_generation_enabled() -> bool {
    depths().without_generation == 0
}

/// Runs `future` with every slug lock lifted.
pub(crate) async fn unlocked<F: Future>(future: F) -> F::Output {
    raised(|depths| depths.unlocked += 1, future).await
}

/// Whether slug locks are lifted right now.
pub(crate) fn is_unlocked() -> bool {
    depths().unlocked > 0
}

/// Whether `SlugChanged` events are muted right now.
pub(crate) fn is_silent() -> bool {
    depths().silent > 0
}

/// Whether history is recorded for every definition right now.
pub(crate) fn is_forcing_history() -> bool {
    depths().force_history > 0
}

/// Whether a regeneration is writing the slugs of model `morph` right now.
pub(crate) fn is_applying(morph: &str) -> bool {
    depths().applying == Some(morph)
}

/// Runs `future` with uniqueness probes taking a shared lock (a collision retry: under MySQL's
/// REPEATABLE READ only a locking read sees the row that won the race).
pub(crate) async fn locking<F: Future>(future: F) -> F::Output {
    raised(|depths| depths.locking += 1, future).await
}

/// Whether uniqueness probes lock the rows they read right now.
pub(crate) fn is_locking() -> bool {
    depths().locking > 0
}

/// Which state flags a write runs with.
#[derive(Debug, Clone, Copy, Default)]
#[allow(clippy::struct_excessive_bools)] // One flag per scope.
pub(crate) struct Flags {
    /// The morph name of the model being written by a regeneration.
    pub(crate) applying: Option<&'static str>,
    pub(crate) unlocked: bool,
    pub(crate) silent: bool,
    pub(crate) force_history: bool,
}

/// Runs `future` with `flags` raised.
pub(crate) async fn with_flags<F: Future>(flags: Flags, future: F) -> F::Output {
    raised(
        |depths| {
            if flags.applying.is_some() {
                depths.applying = flags.applying;
            }
            depths.unlocked += u32::from(flags.unlocked);
            depths.silent += u32::from(flags.silent);
            depths.force_history += u32::from(flags.force_history);
        },
        future,
    )
    .await
}

/// The values the generation passes wrote, by slot.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Written(BTreeMap<String, (String, ChangeReason)>);

/// A row's slots start with `morph \x1f key \x1f`; a new row's key is empty.
fn row(morph: &str, key: Option<&str>) -> String {
    format!("{morph}\u{1f}{}\u{1f}", key.unwrap_or_default())
}

fn slot(morph: &str, key: Option<&str>, column: &str, locale: Option<&str>) -> String {
    format!("{}{column}\u{1f}{}", row(morph, key), locale.unwrap_or_default())
}

fn in_context() -> bool {
    laravel::context::Context::current().is_some()
}

fn load() -> Written {
    context::get_hidden(WRITTEN).unwrap_or_default()
}

fn store(written: &Written) {
    if written.0.is_empty() {
        context::forget_hidden(WRITTEN);
    } else {
        context::add_hidden(WRITTEN, written);
    }
}

/// Remembers that a generation pass wrote `value` into a slot of the row `key` (`None`: a new
/// row), and why.
pub(crate) fn remember(
    morph: &str,
    key: Option<&str>,
    column: &str,
    locale: Option<&str>,
    value: &str,
    reason: ChangeReason,
) {
    if !in_context() {
        return;
    }
    let mut written = load();
    written
        .0
        .insert(slot(morph, key, column, locale), (value.to_owned(), reason));
    store(&written);
}

/// The value a generation pass wrote into the slot, if any: such a value is the package's own,
/// never a hand-typed one.
pub(crate) fn written(morph: &str, key: Option<&str>, column: &str, locale: Option<&str>) -> Option<String> {
    if !in_context() {
        return None;
    }
    load()
        .0
        .remove(&slot(morph, key, column, locale))
        .map(|(value, _)| value)
}

/// Why the slot holds `value`; a value no generation pass wrote was given by hand.
pub(crate) fn reason(morph: &str, key: Option<&str>, column: &str, locale: Option<&str>, value: &str) -> ChangeReason {
    if !in_context() {
        return ChangeReason::Manual;
    }
    match load().0.remove(&slot(morph, key, column, locale)) {
        Some((written, reason)) if written == value => reason,
        _ => ChangeReason::Manual,
    }
}

/// Forgets every value written for the row `key` (after its write, or a dry run).
pub(crate) fn finish(morph: &str, key: Option<&str>) {
    if !in_context() {
        return;
    }
    let mut written = load();
    let prefix = row(morph, key);
    let before = written.0.len();
    written.0.retain(|slot, _| !slot.starts_with(&prefix));
    if written.0.len() != before {
        store(&written);
    }
}

//! Per-request slug state, kept in the hidden context so it never leaks between requests (and
//! travels into queued jobs like the rest of the context).

use std::future::Future;

use laravel::context;
use serde::{Deserialize, Serialize};

use crate::enums::ChangeReason;

const REASONS: &str = "sluggable.reasons";
const WITHOUT_GENERATION: &str = "sluggable.without_generation";
const UNLOCKED: &str = "sluggable.unlocked";
const SILENT: &str = "sluggable.silent";
const FORCE_HISTORY: &str = "sluggable.force_history";
const APPLYING: &str = "sluggable.applying";

#[derive(Debug, Default, Serialize, Deserialize)]
struct Reasons(Vec<(String, ChangeReason)>);

fn key(model: &str, column: &str, locale: Option<&str>, value: &str) -> String {
    format!("{model}\u{1f}{column}\u{1f}{}\u{1f}{value}", locale.unwrap_or_default())
}

fn in_context() -> bool {
    laravel::context::Context::current().is_some()
}

/// Remembers why a model's slug became `value`, for the `SlugChanged` event after the write.
pub(crate) fn remember(model: &str, column: &str, locale: Option<&str>, value: &str, reason: ChangeReason) {
    if !in_context() {
        return;
    }
    let mut reasons: Reasons = context::get_hidden(REASONS).unwrap_or_default();
    let key = key(model, column, locale, value);
    reasons.0.retain(|(known, _)| *known != key);
    reasons.0.push((key, reason));
    context::add_hidden(REASONS, reasons);
}

/// Why a slug became `value` (and forgets it); a slug nobody recorded was given by hand.
pub(crate) fn take_reason(model: &str, column: &str, locale: Option<&str>, value: &str) -> ChangeReason {
    if !in_context() {
        return ChangeReason::Manual;
    }
    let mut reasons: Reasons = context::get_hidden(REASONS).unwrap_or_default();
    let key = key(model, column, locale, value);
    let found = reasons.0.iter().position(|(known, _)| *known == key);
    let reason = found.map_or(ChangeReason::Manual, |index| reasons.0.remove(index).1);
    context::add_hidden(REASONS, reasons);
    reason
}

fn depth(name: &str) -> u32 {
    if in_context() {
        context::get_hidden(name).unwrap_or(0)
    } else {
        0
    }
}

async fn nested<F: Future>(name: &str, future: F) -> F::Output {
    if !in_context() {
        return future.await;
    }
    context::add_hidden(name, depth(name) + 1);
    let output = future.await;
    context::add_hidden(name, depth(name).saturating_sub(1));
    output
}

/// Runs `future` without slug generation.
pub(crate) async fn without_generation<F: Future>(future: F) -> F::Output {
    nested(WITHOUT_GENERATION, future).await
}

/// Whether slugs are generated right now.
pub(crate) fn is_generation_enabled() -> bool {
    depth(WITHOUT_GENERATION) == 0
}

/// Runs `future` with every slug lock lifted.
pub(crate) async fn unlocked<F: Future>(future: F) -> F::Output {
    nested(UNLOCKED, future).await
}

/// Whether slug locks are lifted right now.
pub(crate) fn is_unlocked() -> bool {
    depth(UNLOCKED) > 0
}

/// Whether `SlugChanged` events are muted right now.
pub(crate) fn is_silent() -> bool {
    depth(SILENT) > 0
}

/// Whether history is recorded for every definition right now.
pub(crate) fn is_forcing_history() -> bool {
    depth(FORCE_HISTORY) > 0
}

/// Whether a regeneration is writing its slugs right now.
pub(crate) fn is_applying() -> bool {
    depth(APPLYING) > 0
}

/// Which state flags a write runs with.
#[derive(Debug, Clone, Copy, Default)]
#[allow(clippy::struct_excessive_bools)] // One flag per context counter.
pub(crate) struct Flags {
    pub(crate) applying: bool,
    pub(crate) unlocked: bool,
    pub(crate) silent: bool,
    pub(crate) force_history: bool,
}

/// Runs `future` with `flags` raised.
pub(crate) async fn with_flags<F: Future>(flags: Flags, future: F) -> F::Output {
    let names: Vec<&str> = [
        (flags.applying, APPLYING),
        (flags.unlocked, UNLOCKED),
        (flags.silent, SILENT),
        (flags.force_history, FORCE_HISTORY),
    ]
    .into_iter()
    .filter_map(|(on, name)| on.then_some(name))
    .collect();
    if !in_context() {
        return future.await;
    }
    for name in &names {
        context::add_hidden(name, depth(name) + 1);
    }
    let output = future.await;
    for name in &names {
        context::add_hidden(name, depth(name).saturating_sub(1));
    }
    output
}

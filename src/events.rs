//! The package's events, with the PHP twin's names and fields. A model travels as a
//! [`ModelRef`] (morph name + key), never as a type name.

use laravel::event::Event;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde::Serialize;

use crate::enums::{ChangeReason, RegenerationMode};

/// A model's slug changed, after the write committed.
#[derive(Debug, Clone, PartialEq, Serialize, Event)]
pub struct SlugChanged {
    /// The model.
    pub model: ModelRef,
    /// The slug column.
    pub column: String,
    /// The locale of a locale-map slug.
    pub locale: Option<String>,
    /// The slug before, if any.
    pub previous: Option<String>,
    /// The slug now.
    pub current: String,
    /// Why it changed.
    pub reason: ChangeReason,
}

/// A write hit the slug's unique index and is retried with a fresh slug.
#[derive(Debug, Clone, PartialEq, Serialize, Event)]
pub struct SlugCollisionRetried {
    /// The model's morph name.
    pub model: String,
    /// The slug column.
    pub column: String,
    /// The retry, from 1.
    pub attempt: u32,
}

/// A regeneration run finished.
#[derive(Debug, Clone, PartialEq, Serialize, Event)]
pub struct SlugsRegenerated {
    /// The model's morph name.
    pub model: String,
    /// What the run rewrote.
    pub mode: RegenerationMode,
    /// Rows looked at.
    pub scanned: u64,
    /// Rows whose slugs changed.
    pub changed: u64,
    /// Whether nothing was written.
    pub dry_run: bool,
}

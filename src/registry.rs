//! The sluggable models an application registered with [`observe`](crate::observe), by morph
//! name: how the `sluggable:*` commands and the regeneration job reach a model type from a
//! string, as the PHP twin does with a class name or morph alias.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{LazyLock, PoisonError, RwLock};

use crate::SluggableError;
use crate::actions::{EnsureSlugIndexes, FindDuplicateSlugs, QueueSlugRegeneration, RegenerateSlugs};
use crate::data::{RegenerateSlugsData, RegenerationReport, SlugDuplicate};
use crate::indexes::SlugIndexReport;
use crate::lifecycle::{self, Sluggable};

type Boxed<T> = Pin<Box<dyn Future<Output = Result<T, SluggableError>> + Send>>;

/// The operations a command runs on a model it knows only by morph name.
#[derive(Clone, Copy)]
pub(crate) struct Entry {
    pub(crate) regenerate: fn(RegenerateSlugsData) -> Boxed<RegenerationReport>,
    pub(crate) queue: fn(RegenerateSlugsData) -> Boxed<usize>,
    pub(crate) duplicates: fn(Option<String>, Option<String>) -> Boxed<Vec<SlugDuplicate>>,
    pub(crate) indexes: fn(Option<Vec<String>>, bool) -> Boxed<SlugIndexReport>,
}

// Type registrations only (one entry per model type, the same for every application), never
// request data: a process-wide map is the morph map's equivalent.
static MODELS: LazyLock<RwLock<BTreeMap<&'static str, Entry>>> = LazyLock::new(|| RwLock::new(BTreeMap::new()));

/// Registers `M` under its morph name.
pub(crate) fn register<M: Sluggable>() {
    let entry = Entry {
        regenerate: |data| Box::pin(async move { RegenerateSlugs::new().execute::<M>(&data).await }),
        queue: |data| Box::pin(async move { QueueSlugRegeneration::new().execute::<M>(&data).await }),
        duplicates: |column, locale| {
            Box::pin(async move {
                let definitions = lifecycle::definitions::<M>()?;
                FindDuplicateSlugs::new()
                    .execute(&definitions, column.as_deref(), locale.as_deref())
                    .await
            })
        },
        indexes: |columns, dry_run| {
            Box::pin(async move {
                let definitions = lifecycle::definitions::<M>()?;
                let locales = lifecycle::locales().await;
                EnsureSlugIndexes::new()
                    .execute(&definitions, columns.as_deref(), locales.as_ref(), dry_run)
                    .await
            })
        },
    };
    MODELS
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(M::META.morph, entry);
}

/// The registered model named `morph`.
pub(crate) fn find(morph: &str) -> Option<Entry> {
    MODELS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(morph)
        .copied()
}

/// The morph names of every registered model.
pub(crate) fn names() -> Vec<&'static str> {
    MODELS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .keys()
        .copied()
        .collect()
}

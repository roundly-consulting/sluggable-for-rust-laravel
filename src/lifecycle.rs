//! The host-model glue: the [`Sluggable`] trait, the hook helpers a model calls from its
//! `Hooks`, and [`observe`], which records history and dispatches `SlugChanged` after writes.

use std::future::Future;
use std::sync::Arc;

use laravel::db::Json;
use laravel::event::{Dispatcher, Event};
use laravel::model::{Changes, Created, Deleted, Draft, Model, UpdateBuilder, Updated};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::{GenerateSlugs, RecordSlugHistory};
use crate::config::SluggableConfig;
use crate::data::{GenerateSlugsRequest, GenerationTrigger, SlugChange, SlugGeneration, SlugValue};
use crate::definition::{ResolvedDefinition, SlugColumn, SlugOptions};
use crate::enums::RegenerationMode;
use crate::events::SlugChanged;
use crate::locales::{ConfigSlugLocales, SlugLocales};
use crate::manager::ModelSlugs;
use crate::models::SlugHistory;
use crate::row::{LocaleMap, SlugRow};
use crate::{SluggableError, registry, state};

/// A model with slugs. Implement [`slug_options`](Sluggable::slug_options), call the hook
/// helpers from the model's `Hooks`, and register it with [`observe`]:
///
/// ```ignore
/// #[model(hooks)]
/// pub struct Post { pub id: i64, pub title: String, pub slug: String }
///
/// impl Sluggable for Post {
///     fn slug_options() -> SlugOptions<Self> {
///         SlugOptions::new([SlugDefinition::new(Post::slug).from(Post::title)])
///     }
/// }
///
/// impl Hooks for Post {
///     async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
///         sluggable_for_rust_laravel::creating(draft).await
///     }
///     async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
///         sluggable_for_rust_laravel::updating(self, changes).await
///     }
/// }
/// ```
pub trait Sluggable: Model {
    /// The model's slug definitions.
    fn slug_options() -> SlugOptions<Self>;

    /// The model whose slug is `slug` in the route-key (or first) column, through the locale
    /// chain for a locale map.
    fn find_by_slug(slug: &str) -> impl Future<Output = Result<Option<Self>, SluggableError>> + Send {
        async move { ModelSlugs::<Self>::new().find_by_slug(slug, None, None).await }
    }

    /// Like [`find_by_slug`](Sluggable::find_by_slug), or [`SluggableError::NotFound`].
    fn find_by_slug_or_fail(slug: &str) -> impl Future<Output = Result<Self, SluggableError>> + Send {
        async move { ModelSlugs::<Self>::new().find_by_slug_or_fail(slug, None, None).await }
    }

    /// The model a route segment names: by slug, then by key (with `bind_by_key_fallback`), then
    /// through the history ([`SluggableError::Moved`], rendered as a redirect).
    fn resolve_route(value: &str) -> impl Future<Output = Result<Self, SluggableError>> + Send {
        async move { ModelSlugs::<Self>::new().resolve_route(value).await }
    }
}

/// The settings of the running application, or the defaults outside one.
pub(crate) fn config() -> SluggableConfig {
    if laravel::context::Context::current().is_some() {
        laravel::config()
            .get::<SluggableConfig>()
            .cloned()
            .unwrap_or_else(SluggableConfig::defaults)
    } else {
        SluggableConfig::defaults()
    }
}

/// The bound [`SlugLocales`], or the configured default.
pub(crate) async fn locales() -> Arc<dyn SlugLocales> {
    if laravel::context::Context::current().is_some()
        && let Ok(bound) = laravel::resolve::<dyn SlugLocales>().await
    {
        return Arc::from(bound);
    }
    Arc::new(ConfigSlugLocales::new(config()))
}

/// The model's resolved definitions.
pub(crate) fn definitions<M: Sluggable>() -> Result<Vec<ResolvedDefinition<M>>, SluggableError> {
    M::slug_options().resolve(&config())
}

/// Call from `Hooks::creating`: generates the draft's slugs.
///
/// # Errors
///
/// A [`SluggableError`] (as a framework error) when a slug can't be made.
pub async fn creating<M: Sluggable>(draft: &mut Draft<M>) -> laravel::Result<()> {
    if !state::is_generation_enabled() || state::is_applying(M::META.morph) {
        return Ok(());
    }
    let definitions = definitions::<M>()?;
    let locales = locales().await;
    let generation = GenerateSlugs::new()
        .execute(
            &definitions,
            &GenerateSlugsRequest {
                row: SlugRow::Draft(draft),
                key: None,
                changes: None,
                trigger: GenerationTrigger::Creating,
                mode: None,
                force: false,
                columns: None,
                locales: None,
            },
            locales.as_ref(),
        )
        .await?;
    for (column, value) in generation.writes {
        if let Some(definition) = definitions.iter().find(|definition| definition.column_name() == column) {
            write_draft(draft, &definition.column, value);
        }
    }
    Ok(())
}

/// Call from `Hooks::updating`: regenerates, normalises or re-checks the model's slugs. An
/// update that clears an `exclude_trashed` column first runs the restore checks.
///
/// # Errors
///
/// A [`SluggableError`] (as a framework error) when a slug can't be made or is locked.
pub async fn updating<M: Sluggable>(model: &mut M, changes: &Changes<M>) -> laravel::Result<()> {
    if !state::is_generation_enabled() || state::is_applying(M::META.morph) {
        return Ok(());
    }
    let definitions = definitions::<M>()?;
    let locales = locales().await;
    let restoring = definitions.iter().any(|definition| {
        definition.trashed.is_some_and(|trashed| {
            changes.has(trashed) && changes.old(trashed).is_some() && trashed.get(model).is_none()
        })
    });
    let triggers: &[GenerationTrigger] = if restoring {
        &[GenerationTrigger::Restoring, GenerationTrigger::Updating]
    } else {
        &[GenerationTrigger::Updating]
    };
    for trigger in triggers {
        let generation = generate_for(
            model,
            Some(changes),
            *trigger,
            None,
            false,
            None,
            None,
            &definitions,
            locales.as_ref(),
        )
        .await?;
        apply(model, &definitions, generation.writes);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)] // One value per field of the generation request.
pub(crate) async fn generate_for<M: Sluggable>(
    model: &M,
    changes: Option<&Changes<M>>,
    trigger: GenerationTrigger,
    mode: Option<RegenerationMode>,
    force: bool,
    columns: Option<Vec<String>>,
    locales_filter: Option<Vec<String>>,
    definitions: &[ResolvedDefinition<M>],
    locales: &dyn SlugLocales,
) -> Result<SlugGeneration, SluggableError> {
    GenerateSlugs::new()
        .execute(
            definitions,
            &GenerateSlugsRequest {
                row: SlugRow::Model(model),
                key: Some(M::META.key.get(model).clone()),
                changes,
                trigger,
                mode,
                force,
                columns,
                locales: locales_filter,
            },
            locales,
        )
        .await
}

/// Writes generated values onto the model in memory.
pub(crate) fn apply<M: Model>(
    model: &mut M,
    definitions: &[ResolvedDefinition<M>],
    writes: Vec<(&'static str, SlugValue)>,
) {
    for (column, value) in writes {
        let Some(definition) = definitions.iter().find(|definition| definition.column_name() == column) else {
            continue;
        };
        // `Column::__get_mut` is the framework's (hidden) field accessor; it is the only way to
        // set a column of a generic model. Kept to this one function.
        match (&definition.column, value) {
            (SlugColumn::Text(column), SlugValue::Text(text)) => *column.__get_mut(model) = text.unwrap_or_default(),
            (SlugColumn::Nullable(column), SlugValue::Text(text)) => *column.__get_mut(model) = text,
            (SlugColumn::Map(column), SlugValue::Map(map)) => *column.__get_mut(model) = Json(map),
            (SlugColumn::NullableMap(column), SlugValue::Map(map)) => *column.__get_mut(model) = nullable_map(map),
            _ => {}
        }
    }
}

fn write_draft<M: Model>(draft: &mut Draft<M>, column: &SlugColumn<M>, value: SlugValue) {
    match (column, value) {
        (SlugColumn::Text(column), SlugValue::Text(text)) => draft.set(*column, text.unwrap_or_default()),
        (SlugColumn::Nullable(column), SlugValue::Text(text)) => draft.set(*column, text),
        (SlugColumn::Map(column), SlugValue::Map(map)) => draft.set(*column, Json(map)),
        (SlugColumn::NullableMap(column), SlugValue::Map(map)) => draft.set(*column, nullable_map(map)),
        _ => {}
    }
}

fn nullable_map(map: LocaleMap) -> Option<Json<LocaleMap>> {
    (!map.is_empty()).then_some(Json(map))
}

/// Registers `M` with the package: history and `SlugChanged` after its writes, history purged on
/// delete, and its morph name for the `sluggable:*` commands and the regeneration job. Call once,
/// from a provider's `register` (`sluggable_for_rust_laravel::observe::<Post>(app.events())`) or
/// the application's `with_events`.
pub fn observe<M: Sluggable>(events: &mut Dispatcher) {
    registry::register::<M>();
    events.listen_at_dispatch(async |event: Event<Created<M>>| -> laravel::Result<()> {
        saved::<M>(&event.model, None).await?;
        Ok(())
    });
    events.listen_at_dispatch(async |event: Event<Updated<M>>| -> laravel::Result<()> {
        saved::<M>(&event.model, Some(&event.changes)).await?;
        Ok(())
    });
    events.listen_at_dispatch(async |event: Event<Deleted<M>>| -> laravel::Result<()> {
        deleted::<M>(&event.model).await?;
        Ok(())
    });
}

/// After a create or update: the slugs that changed go to the history and out as `SlugChanged`.
pub(crate) async fn saved<M: Sluggable>(model: &M, changes: Option<&Changes<M>>) -> Result<(), SluggableError> {
    // A create's hook knew no key yet; an update's did.
    let key = changes.map(|_| M::META.key.get(model).to_string());
    let result = persist(model, changes, key.as_deref()).await;
    state::finish(M::META.morph, key.as_deref());
    result
}

async fn persist<M: Sluggable>(
    model: &M,
    changes: Option<&Changes<M>>,
    key: Option<&str>,
) -> Result<(), SluggableError> {
    if !state::is_generation_enabled() {
        return Ok(());
    }
    let definitions = definitions::<M>()?;
    let mut persisted = Vec::new();
    for definition in &definitions {
        let row = SlugRow::Model(model);
        let column = definition.column_name();
        if definition.is_localized() {
            let previous = changes.map_or_else(LocaleMap::new, |changes| {
                definition.column.map(&SlugRow::Original(changes))
            });
            for (locale, value) in definition.column.map(&row) {
                if previous.get(&locale) != Some(&value) {
                    persisted.push(change::<M>(
                        key,
                        column,
                        Some(&locale),
                        previous.get(&locale).cloned(),
                        value,
                    ));
                }
            }
            continue;
        }
        let previous = changes.and_then(|changes| definition.column.text(&SlugRow::Original(changes)));
        if let Some(value) = definition.column.text(&row)
            && Some(&value) != previous.as_ref()
        {
            persisted.push(change::<M>(key, column, None, previous, value));
        }
    }
    if persisted.is_empty() {
        return Ok(());
    }
    RecordSlugHistory::new()
        .execute(model, &definitions, &persisted)
        .await?;
    if state::is_silent() {
        return Ok(());
    }
    for change in persisted {
        laravel::event::dispatch(SlugChanged {
            model: model_ref::<M>(model),
            column: change.column,
            locale: change.locale,
            previous: change.previous,
            current: change.current,
            reason: change.reason,
        })
        .await?;
    }
    Ok(())
}

/// The reference to `model`: its morph name and key (a number when the key is one).
pub(crate) fn model_ref<M: Model>(model: &M) -> ModelRef {
    let key = M::META.key.get(model).to_string();
    match key.parse::<i64>() {
        Ok(number) => ModelRef::new(M::META.morph, number),
        Err(_) => ModelRef::new(M::META.morph, key),
    }
}

fn change<M: Model>(
    key: Option<&str>,
    column: &str,
    locale: Option<&str>,
    previous: Option<String>,
    current: String,
) -> SlugChange {
    SlugChange {
        column: column.to_owned(),
        locale: locale.map(str::to_owned),
        reason: state::reason(M::META.morph, key, column, locale, &current),
        previous,
        current,
    }
}

/// After a delete: the model's history goes with it.
pub(crate) async fn deleted<M: Sluggable>(model: &M) -> Result<(), SluggableError> {
    let definitions = definitions::<M>()?;
    if !definitions.iter().any(|definition| definition.keep_history) {
        return Ok(());
    }
    let Ok(id) = crate::models::history_id::<M>(M::META.key.get(model)) else {
        return Ok(());
    };
    SlugHistory::query()
        .filter(SlugHistory::sluggable_type.eq(M::META.morph))
        .filter(SlugHistory::sluggable_id.eq(id))
        .delete()
        .await?;
    Ok(())
}

/// Writes generated values through the framework's update (the `updating` hook and `Updated`
/// included).
pub(crate) async fn write<M: Model>(
    model: &mut M,
    definitions: &[ResolvedDefinition<M>],
    writes: Vec<(&'static str, SlugValue)>,
) -> Result<(), SluggableError> {
    // `UpdateBuilder` is the builder `update!` expands to; it is the one way to update columns of
    // a generic model. Kept to this one function.
    let mut builder = UpdateBuilder::new(model);
    for (column, value) in writes {
        let Some(definition) = definitions.iter().find(|definition| definition.column_name() == column) else {
            continue;
        };
        builder = match (&definition.column, value) {
            (SlugColumn::Text(column), SlugValue::Text(text)) => builder.set(*column, text.unwrap_or_default()),
            (SlugColumn::Nullable(column), SlugValue::Text(text)) => builder.set(*column, text),
            (SlugColumn::Map(column), SlugValue::Map(map)) => builder.set(*column, Json(map)),
            (SlugColumn::NullableMap(column), SlugValue::Map(map)) => builder.set(*column, nullable_map(map)),
            _ => builder,
        };
    }
    builder.await?;
    Ok(())
}

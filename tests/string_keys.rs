//! Slug history for models keyed by UUID or ULID (`SLUGGABLE_KEY_TYPE=uuid|ulid`), built with the
//! `uuid-keys` / `ulid-keys` feature: `cargo test --features sqlite,uuid-keys --test string_keys`.

#![cfg(any(feature = "uuid-keys", feature = "ulid-keys"))]
#![allow(missing_docs)] // Host-style fixtures.

mod common;

use laravel::model::{Changes, Draft, Hooks, create, model, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use sluggable_for_rust_laravel::{
    HistoryId, SlugDefinition, SlugHistory, SlugOptions, Sluggable, SluggableError, UpdatePolicy, history_key_type,
};

#[cfg(feature = "uuid-keys")]
#[model(table = "tickets", morph = "keyed_thing", hooks)]
pub struct Thing {
    pub id: laravel::str::Uuid,
    pub title: String,
    #[default]
    pub slug: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

#[cfg(feature = "ulid-keys")]
#[model(table = "lots", morph = "keyed_thing", hooks)]
pub struct Thing {
    pub id: laravel::str::Ulid,
    pub title: String,
    #[default]
    pub slug: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl Sluggable for Thing {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(Thing::slug)
            .from(Thing::title)
            .on_update(UpdatePolicy::WhenSourceChanges)
            .keep_history(true)
            .redirect_from_history(true)
            .route_key(true)])
    }
}

impl Hooks for Thing {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

fn keyed() -> Application {
    common::configure()
        .with_envs([("SLUGGABLE_KEY_TYPE", history_key_type())])
        .with_events(|events, _| sluggable_for_rust_laravel::observe::<Thing>(events))
        .create()
}

#[laravel::test(app = keyed)]
async fn a_string_keyed_model_keeps_its_history(_app: Application) -> laravel::Result<()> {
    let mut thing = create!(Thing { title: "Old Name", .. }).await?;
    update!(thing { title: "New Name" }).await?;
    assert_eq!(thing.slug, "new-name");

    let entries = SlugHistory::query().get().await?;
    assert_eq!(entries.len(), 1);
    let id: HistoryId = thing.id.clone();
    assert_eq!(entries[0].sluggable_id, id);
    assert_eq!(entries[0].slug, "old-name");

    let Err(SluggableError::Moved { current, .. }) = Thing::resolve_route("old-name").await else {
        panic!("the old slug should redirect");
    };
    assert_eq!(current, "new-name");

    thing.delete().await?;
    assert_eq!(SlugHistory::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = keyed)]
async fn an_integer_key_type_is_refused_at_boot(_app: Application) {
    let app = common::configure()
        .with_envs([("SLUGGABLE_KEY_TYPE", "bigint")])
        .create();
    let error = app.boot().await.err().map(|error| error.to_string());
    assert!(error.is_some_and(|error| error.contains(&format!("expected {}", history_key_type()))));
}

//! Slug history for models keyed by UUID or ULID (`SLUGGABLE_KEY_TYPE=uuid|ulid`), built with the
//! `uuid-keys` / `ulid-keys` feature: `cargo test --features sqlite,uuid-keys --test string_keys`.

#![cfg(any(feature = "uuid-keys", feature = "ulid-keys"))]
#![allow(missing_docs)] // Host-style fixtures.

mod common;

use laravel::model::{Changes, Draft, Hooks, create, model, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use sluggable_for_rust_laravel::data::RegenerateSlugsData;
use sluggable_for_rust_laravel::{
    HistoryId, SlugDefinition, SlugHistory, SlugOptions, Sluggable, SluggableError, SluggableManager, UpdatePolicy,
    history_key_type,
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
    pub id: HistoryId,
    pub title: String,
    #[default]
    pub slug: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl sluggable_for_rust_laravel::SoftDeletable for Thing {}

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
    let id: HistoryId = thing.id;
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

async fn seed_unslugged(titles: &[&str]) -> laravel::Result<Vec<Thing>> {
    let mut things = Vec::new();
    for title in titles {
        things.push(
            SluggableManager
                .without_generation(async { create!(Thing { title: *title, .. }).await })
                .await?,
        );
    }
    Ok(things)
}

// The framework's `chunk_by_id` reads integer keys only: regeneration and the duplicate scan page
// on the key itself, as PHP's `lazyById` does with a string key.
#[laravel::test(app = keyed)]
async fn a_string_keyed_model_regenerates_page_by_page(_app: Application) -> laravel::Result<()> {
    seed_unslugged(&["One", "Two", "One"]).await?;
    let report = SluggableManager
        .model::<Thing>()
        .regenerate(&RegenerateSlugsData {
            chunk: 1,
            ..RegenerateSlugsData::default()
        })
        .await?;
    assert_eq!((report.scanned, report.changed), (3, 3));
    let mut stored: Vec<String> = Thing::query()
        .get()
        .await?
        .into_iter()
        .map(|thing| thing.slug)
        .collect();
    stored.sort();
    assert_eq!(stored, ["one", "one-2", "two"]);
    Ok(())
}

// Named keys bind as the model's own key type, so a uuid/ulid column on PostgreSQL matches them
// (a text bind fails there with `uuid = text`).
#[laravel::test(app = keyed)]
async fn a_string_keyed_model_regenerates_named_keys(_app: Application) -> laravel::Result<()> {
    let things = seed_unslugged(&["One", "Two"]).await?;
    let report = SluggableManager
        .model::<Thing>()
        .regenerate(&RegenerateSlugsData {
            keys: Some(vec![things[1].id.to_string()]),
            ..RegenerateSlugsData::default()
        })
        .await?;
    assert_eq!((report.scanned, report.changed), (1, 1));
    Ok(())
}

#[laravel::test(app = keyed)]
async fn a_string_keyed_model_lists_its_duplicates(_app: Application) -> laravel::Result<()> {
    let things = seed_unslugged(&["Dup", "Dup", "Fine"]).await?;
    for (mut thing, slug) in things.into_iter().zip(["dup", "dup", "fine"]) {
        SluggableManager
            .without_generation(async { update!(thing { slug: slug }).await })
            .await?;
    }
    let findings = SluggableManager.model::<Thing>().duplicates(None, None).await?;
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!((findings[0].slug.as_str(), findings[0].keys.len()), ("dup", 2));
    Ok(())
}

// Q28: ULID keys bind lower case, as PHP's `HasUlids` stores them, so the keyset walks page through
// the rows PHP wrote: the cursor moves past each lower-case key.
#[cfg(feature = "ulid-keys")]
#[laravel::test(app = keyed)]
async fn lower_case_ulids_walk_every_row(_app: Application) -> laravel::Result<()> {
    seed_unslugged(&["One", "Two", "Three"]).await?;
    let ids: Vec<String> = laravel::db::table("lots").select(["id"]).pluck("id").await?;
    assert!(ids.iter().all(|id| *id == id.to_lowercase()), "{ids:?}");
    let things = SluggableManager.model::<Thing>();
    let data = RegenerateSlugsData {
        chunk: 1,
        dry_run: true,
        ..RegenerateSlugsData::default()
    };
    let walk = things.regenerate(&data);
    let Ok(walked) = tokio::time::timeout(std::time::Duration::from_secs(30), walk).await else {
        panic!("it repeated a page forever");
    };
    assert_eq!(walked?.scanned, 3);
    let scan = things.duplicates(None, None);
    let Ok(scanned) = tokio::time::timeout(std::time::Duration::from_secs(30), scan).await else {
        panic!("the duplicate scan repeated a page forever");
    };
    assert!(scanned?.is_empty());
    Ok(())
}

// Q28: the history stores a ULID key lower case, as PHP's `HasUlids` writes it, so PHP's
// `whereKey` finds the model a retired slug names.
#[cfg(feature = "ulid-keys")]
#[laravel::test(app = keyed)]
async fn the_history_stores_ulid_keys_lower_case(_app: Application) -> laravel::Result<()> {
    let mut thing = create!(Thing { title: "Old Name", .. }).await?;
    update!(thing { title: "New Name" }).await?;
    let stored: Vec<String> = laravel::db::table("slug_history")
        .select(["sluggable_id"])
        .pluck("sluggable_id")
        .await?;
    assert_eq!(stored, vec![thing.id.to_string().to_lowercase()]);
    let found = SluggableManager
        .model::<Thing>()
        .find_in_history("old-name", None, None)
        .await?;
    assert_eq!(found.map(|found| found.id), Some(thing.id));
    Ok(())
}

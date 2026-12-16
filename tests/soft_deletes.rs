//! Q25: a model whose `SoftDeletable::DELETED_AT` names a column hides its trashed rows from every
//! lookup PHP's `SoftDeletes` scope hides them from (`findBySlug`, route binding, the history),
//! without naming the column on each slug definition.

#![cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
#![allow(missing_docs)] // Host-style fixtures.

mod common;

use laravel::model::{Changes, Draft, Hooks, create, model, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use sluggable_for_rust_laravel::{
    SlugDefinition, SlugOptions, Sluggable, SluggableError, SluggableManager, SoftDeletable, UpdatePolicy,
};

#[model(table = "posts", morph = "trashable_post", hooks)]
pub struct TrashablePost {
    pub id: i64,
    pub title: String,
    #[default]
    pub slug: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub deleted_at: Option<Timestamp>,
}

impl SoftDeletable for TrashablePost {
    const DELETED_AT: Option<&'static str> = Some("deleted_at");
}

impl Sluggable for TrashablePost {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(TrashablePost::slug)
            .from(TrashablePost::title)
            .on_update(UpdatePolicy::WhenSourceChanges)
            .keep_history(true)
            .redirect_from_history(true)
            .bind_by_key_fallback(true)
            .route_key(true)])
    }
}

impl Hooks for TrashablePost {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

fn app() -> Application {
    common::configure()
        .with_events(|events, _| sluggable_for_rust_laravel::observe::<TrashablePost>(events))
        .create()
}

#[laravel::test(app = app)]
async fn a_trashed_model_is_hidden_from_every_lookup(_app: Application) -> laravel::Result<()> {
    let mut post = create!(TrashablePost { title: "Old Name", .. }).await?;
    update!(post { title: "New Name" }).await?;
    let slugs = SluggableManager.model::<TrashablePost>();
    assert!(slugs.find_by_slug("new-name", None, None).await?.is_some());
    assert!(slugs.find_in_history("old-name", None, None).await?.is_some());

    let now = laravel::now().timestamp();
    update!(post { deleted_at: Some(now) }).await?;
    assert!(slugs.find_by_slug("new-name", None, None).await?.is_none());
    assert!(TrashablePost::find_by_slug("new-name").await?.is_none());
    assert!(slugs.find_in_history("old-name", None, None).await?.is_none());
    for value in ["new-name", "old-name", &post.id.to_string()] {
        assert!(
            matches!(
                TrashablePost::resolve_route(value).await,
                Err(SluggableError::NotFound { .. })
            ),
            "{value}"
        );
    }
    Ok(())
}

//! Regression tests for the claude.ai chat review findings (each failed before its fix).

#![allow(missing_docs)] // Host-style fixtures.

mod common;

use common::{HistoryPost, Post, TeamPost, configure, create};
use laravel::event;
use laravel::model::{Changes, Draft, Hooks, create, model, update};
use laravel::routing::Params;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;
use sluggable_for_rust_laravel::data::RegenerateSlugsData;
use sluggable_for_rust_laravel::{
    ChangeReason, RegenerationMode, SlugChanged, SlugDefinition, SlugOptions, Sluggable, SluggableManager, retrying,
};

// ---- F1 ----
/// Unique within `published`, a column the database defaults to `false`.
#[model(table = "posts", morph = "published_post", hooks)]
pub struct PublishedPost {
    pub id: i64,
    pub title: String,
    #[default]
    pub slug: String,
    pub team_id: Option<i64>,
    #[default]
    pub published: bool,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub deleted_at: Option<Timestamp>,
}

impl Sluggable for PublishedPost {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(PublishedPost::slug)
            .from(PublishedPost::title)
            .unique_within(PublishedPost::published)])
    }
}

impl Hooks for PublishedPost {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

#[laravel::test(app = create)]
async fn an_unset_defaulted_scope_column_still_scopes_uniqueness(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let first = create!(PublishedPost { title: "Same", .. }).await?;
    let second = create!(PublishedPost { title: "Same", .. }).await?;
    assert_eq!((first.slug.as_str(), second.slug.as_str()), ("same", "same-2"));
    // An unset nullable scope column is still read as NULL.
    let team = create!(TeamPost { title: "Solo", .. }).await?;
    let scoped = create!(TeamPost {
        title: "Solo",
        team_id: Some(1),
        ..
    })
    .await?;
    assert_eq!((team.slug.as_str(), scoped.slug.as_str()), ("solo", "solo"));
    Ok(())
}


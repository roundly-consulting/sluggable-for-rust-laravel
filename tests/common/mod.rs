//! Host fixtures: test models on `posts` and `pages`, and the test application.

#![allow(dead_code)]

use laravel::db::Json;
use laravel::event::Dispatcher;
use laravel::foundation::ApplicationBuilder;
use laravel::model::{Changes, Draft, Hooks, model};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use sluggable_for_rust_laravel::{
    LocaleMap, SlugDefinition, SlugOptions, Sluggable, SluggableServiceProvider, UpdatePolicy, observe,
};

laravel::db::migrations!(fn fixture_migrations = "tests/migrations");

pub const DIR: &str = env!("CARGO_MANIFEST_DIR");

#[model(table = "posts", morph = "post", hooks)]
pub struct Post {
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

impl sluggable_for_rust_laravel::SoftDeletable for Post {}

impl Sluggable for Post {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(Post::slug).from(Post::title)])
    }
}

impl Hooks for Post {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

#[model(table = "posts", morph = "history_post", hooks)]
pub struct HistoryPost {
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

impl sluggable_for_rust_laravel::SoftDeletable for HistoryPost {}

impl Sluggable for HistoryPost {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(HistoryPost::slug)
            .from(HistoryPost::title)
            .on_update(UpdatePolicy::WhenSourceChanges)
            .keep_history(true)
            .redirect_from_history(true)
            .bind_by_key_fallback(true)
            .soft_deletes(HistoryPost::deleted_at)
            .route_key(true)])
    }
}

impl Hooks for HistoryPost {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

#[model(table = "posts", morph = "team_post", hooks)]
pub struct TeamPost {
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

impl sluggable_for_rust_laravel::SoftDeletable for TeamPost {}

impl Sluggable for TeamPost {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(TeamPost::slug)
            .from(TeamPost::title)
            .unique_within(TeamPost::team_id)
            .max_length(20)])
    }
}

impl Hooks for TeamPost {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

#[model(table = "posts", morph = "locked_post", hooks)]
pub struct LockedPost {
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

impl sluggable_for_rust_laravel::SoftDeletable for LockedPost {}

impl Sluggable for LockedPost {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(LockedPost::slug)
            .from(LockedPost::title)
            .on_update(UpdatePolicy::Always)
            .lock_when(|row| row.get(LockedPost::published).copied().unwrap_or(false))])
    }
}

impl Hooks for LockedPost {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

#[model(table = "pages", morph = "page", hooks)]
pub struct Page {
    pub id: i64,
    pub title: Json<LocaleMap>,
    pub slug: Option<Json<LocaleMap>>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl sluggable_for_rust_laravel::SoftDeletable for Page {}

impl Sluggable for Page {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(Page::slug).from(Page::title).route_key(true)])
    }
}

impl Hooks for Page {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

/// A locale map from pairs.
pub fn map<const N: usize>(pairs: [(&str, &str); N]) -> Json<LocaleMap> {
    Json(
        pairs
            .iter()
            .map(|(locale, value)| ((*locale).to_owned(), (*value).to_owned()))
            .collect(),
    )
}

pub fn observe_all(events: &mut Dispatcher) {
    observe::<Post>(events);
    observe::<HistoryPost>(events);
    observe::<TeamPost>(events);
    observe::<LockedPost>(events);
    observe::<Page>(events);
}

/// SQLite in memory, unless the run names a database (the PostgreSQL CI leg).
pub fn database() -> Vec<(&'static str, &'static str)> {
    if std::env::var_os("DB_CONNECTION").is_some() {
        Vec::new()
    } else {
        vec![("DB_CONNECTION", "sqlite"), ("DATABASE_URL", "sqlite::memory:")]
    }
}

pub fn configure() -> ApplicationBuilder {
    testing_for_rust_laravel::app::configure(DIR, SluggableServiceProvider)
        .with_envs(database())
        .with_envs([
            ("SLUGGABLE_SUPPORTED_LOCALES", "en,sk"),
            ("SLUGGABLE_FALLBACK_LOCALE", "en"),
        ])
        .with_migrations(fixture_migrations())
        .with_events(|events, _| observe_all(events))
        .refresh_database()
}

pub fn create() -> Application {
    configure().create()
}

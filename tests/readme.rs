//! The README's usage example, run as written.

#![allow(missing_docs)] // Host-style fixture types.

use laravel::model::{Changes, Draft, Hooks, create, model};
use laravel::testing::prelude::*;
use sluggable_for_rust_laravel::{
    SlugDefinition, SlugOptions, Sluggable, SluggableServiceProvider, SoftDeletable, observe,
};

laravel::db::migrations!(fn fixture_migrations = "tests/migrations");

#[model(table = "readme_posts", hooks)]
pub struct Post {
    pub id: i64,
    pub title: String,
    #[default]
    pub slug: String,
}

impl Sluggable for Post {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(Post::slug).from(Post::title)])
    }
}

impl SoftDeletable for Post {} // or `const DELETED_AT`: trashed rows don't resolve

impl Hooks for Post {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

fn create() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs(if std::env::var_os("DB_CONNECTION").is_some() {
            Vec::new()
        } else {
            vec![("DB_CONNECTION", "sqlite"), ("DATABASE_URL", "sqlite::memory:")]
        })
        .with_migrations(fixture_migrations())
        .refresh_database()
        .with_providers(|providers| {
            providers.add(SluggableServiceProvider);
        })
        .with_events(|events, _| observe::<Post>(events))
        .create()
}

// As written in the README.
async fn slugs() -> laravel::Result<()> {
    let post = create!(Post {
        title: "Žltý kôň", ..
    })
    .await?;
    assert_eq!(post.slug, "zlty-kon");
    let again = create!(Post {
        title: "Žltý kôň", ..
    })
    .await?;
    assert_eq!(again.slug, "zlty-kon-2");
    let found = Post::find_by_slug("zlty-kon-2").await?;
    assert_eq!(found.map(|post| post.id), Some(again.id));
    Ok(())
}

#[laravel::test(app = create)]
async fn the_readme_example_works(app: Application) -> laravel::Result<()> {
    let _ = &app;
    slugs().await
}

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

impl sluggable_for_rust_laravel::SoftDeletable for PublishedPost {}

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

// ---- F2 ----
/// A model with a plain string key.
#[model(table = "codes", morph = "code", hooks)]
pub struct Code {
    pub id: String,
    pub title: String,
    #[default]
    pub slug: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl sluggable_for_rust_laravel::SoftDeletable for Code {}

impl Sluggable for Code {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(Code::slug).from(Code::title)])
    }
}

impl Hooks for Code {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }
}

#[laravel::test(app = create)]
async fn a_numeric_looking_string_key_is_regenerated(app: Application) -> laravel::Result<()> {
    let _ = &app;
    SluggableManager
        .without_generation(async {
            create!(Code {
                id: "007",
                title: "Bond",
                ..
            })
            .await
        })
        .await?;
    let report = SluggableManager
        .model::<Code>()
        .regenerate(&RegenerateSlugsData {
            mode: RegenerationMode::All,
            keys: Some(vec!["007".to_owned()]),
            ..RegenerateSlugsData::default()
        })
        .await?;
    assert_eq!(report.scanned, 1);
    assert_eq!(Code::find_or_fail("007".to_owned()).await?.slug, "bond");
    Ok(())
}

// ---- F3 ----
#[laravel::test(app = create)]
async fn a_retried_slug_is_reported_as_a_collision_retry(app: Application) -> laravel::Result<()> {
    let _ = &app;
    SluggableManager.model::<Post>().indexes(false, None).await?;
    create!(Post { title: "Race", .. }).await?;
    let events = event::fake().only::<SlugChanged>();
    let mut attempts = 0;
    let post = retrying::<Post, _, _, _>(|| {
        attempts += 1;
        let first = attempts == 1;
        async move {
            if first {
                SluggableManager
                    .without_generation(async {
                        create!(Post {
                            title: "Race",
                            slug: "race",
                            ..
                        })
                        .await
                    })
                    .await
            } else {
                create!(Post { title: "Race", .. }).await
            }
        }
    })
    .await?;
    assert_eq!(post.slug, "race-2");
    events.assert_dispatched_where::<SlugChanged>(|event| {
        event.current == "race-2" && event.reason == ChangeReason::CollisionRetry
    });
    Ok(())
}

// ---- F4 ----
#[laravel::test(app = create)]
async fn a_duplicate_scope_is_reported_as_json_values(app: Application) -> laravel::Result<()> {
    for _ in 0..2 {
        SluggableManager
            .without_generation(async {
                create!(TeamPost {
                    title: "Dup",
                    slug: "dup",
                    team_id: Some(5),
                    ..
                })
                .await
            })
            .await?;
    }
    let findings = SluggableManager.model::<TeamPost>().duplicates(None, None).await?;
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(json!(findings[0].scope), json!([["team_id", 5]]));
    app.command("sluggable:duplicates team_post")
        .await
        .assert_successful()
        .assert_output_contains(r#"{"team_id":5}"#);
    Ok(())
}

// ---- F5 ----
/// A prefix whose slug is longer than its text (`Щ` transliterates to `shch`).
#[model(table = "posts", morph = "cyrillic_post", hooks)]
pub struct CyrillicPost {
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

impl sluggable_for_rust_laravel::SoftDeletable for CyrillicPost {}

impl Sluggable for CyrillicPost {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(CyrillicPost::slug)
            .from(CyrillicPost::title)
            .prefix("ЩЩЩЩЩЩЩ")
            .max_length(16)])
    }
}

impl Hooks for CyrillicPost {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }
}

/// An empty prefix takes no room.
#[model(table = "posts", morph = "empty_prefix_post", hooks)]
pub struct EmptyPrefixPost {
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

impl sluggable_for_rust_laravel::SoftDeletable for EmptyPrefixPost {}

impl Sluggable for EmptyPrefixPost {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(EmptyPrefixPost::slug)
            .from(EmptyPrefixPost::title)
            .prefix("")
            .suffix("abcdef")
            .max_length(8)])
    }
}

impl Hooks for EmptyPrefixPost {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }
}

#[laravel::test(app = create)]
async fn the_affix_room_is_measured_on_the_slugged_affix(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let refused = SluggableManager.model::<CyrillicPost>().options();
    assert!(
        refused.is_err(),
        "a prefix that slugs to 21 characters leaves no room in 16"
    );
    let post = create!(EmptyPrefixPost { title: "Hi", .. }).await?;
    assert_eq!(post.slug, "h-abcdef");
    Ok(())
}

// ---- F6 ----
async fn show(Params(slug): Params<String>) -> laravel::Result<String> {
    Ok(HistoryPost::resolve_route(&slug).await?.title)
}

fn with_blog_routes() -> Application {
    configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/blog/{post}", show);
                route.get("/pages/page-{post}", show);
            });
        })
        .create()
}

#[laravel::test(app = with_blog_routes)]
async fn a_moved_slug_equal_to_a_static_segment_redirects(app: Application) -> laravel::Result<()> {
    let mut post = create!(HistoryPost { title: "Blog", .. }).await?;
    update!(post { title: "News" }).await?;
    app.get("/blog/blog")
        .await
        .assert_status(301)
        .assert_redirect_to("/blog/news");
    app.get("/pages/page-blog")
        .await
        .assert_status(301)
        .assert_redirect_to("/pages/page-news");
    Ok(())
}

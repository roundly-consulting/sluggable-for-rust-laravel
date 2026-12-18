//! Regression tests for the wave 2a dual-review findings (each failed before its fix).

#![allow(missing_docs)] // Host-style fixtures.

mod common;

use std::time::Duration;

use common::{HistoryPost, Post, TeamPost, configure, create, map};
use laravel::db::Json;
use laravel::event;
use laravel::model::{Changes, Draft, Hooks, create, model, update};
use laravel::routing::Params;
use laravel::str::Uuid;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::Valid;
use serde_json::json;
use sluggable_for_rust_laravel::data::RegenerateSlugsData;
use sluggable_for_rust_laravel::{
    ChangeReason, LocaleMap, SlugChanged, SlugDefinition, SlugOptions, Sluggable, SluggableConfig, SluggableError,
    SluggableManager, UniqueSlug, UpdatePolicy, retrying,
};

#[model(table = "posts", morph = "churn_post", hooks)]
pub struct ChurnPost {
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

impl sluggable_for_rust_laravel::SoftDeletable for ChurnPost {}

impl Sluggable for ChurnPost {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(ChurnPost::slug)
            .from(ChurnPost::title)
            .on_update(UpdatePolicy::Always)])
    }
}

impl Hooks for ChurnPost {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

#[model(table = "posts", morph = "bin_post", hooks)]
pub struct BinPost {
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

impl sluggable_for_rust_laravel::SoftDeletable for BinPost {}

impl Sluggable for BinPost {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(BinPost::slug)
            .from(BinPost::title)
            .exclude_trashed(BinPost::deleted_at)])
    }
}

impl Hooks for BinPost {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

#[model(table = "pages", morph = "de_page", hooks)]
pub struct DePage {
    pub id: i64,
    pub title: Json<LocaleMap>,
    pub slug: Option<Json<LocaleMap>>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl sluggable_for_rust_laravel::SoftDeletable for DePage {}

impl Sluggable for DePage {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(DePage::slug).from(DePage::title)])
    }
}

impl Hooks for DePage {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

/// A model with a plain string key: PHP never treats a route value as such a key.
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
        SlugOptions::new([SlugDefinition::new(Code::slug)
            .from(Code::title)
            .bind_by_key_fallback(true)])
    }
}

impl Hooks for Code {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }
}

/// A uuid-keyed model.
#[model(table = "tickets", morph = "ticket", hooks)]
pub struct Ticket {
    pub id: Uuid,
    pub title: String,
    #[default]
    pub slug: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl sluggable_for_rust_laravel::SoftDeletable for Ticket {}

impl Sluggable for Ticket {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(Ticket::slug)
            .from(Ticket::title)
            .bind_by_key_fallback(true)])
    }
}

impl Hooks for Ticket {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }
}

fn app_with(envs: &'static [(&'static str, &'static str)]) -> Application {
    configure()
        .with_envs(envs.iter().copied())
        .with_events(|events, _| {
            sluggable_for_rust_laravel::observe::<ChurnPost>(events);
            sluggable_for_rust_laravel::observe::<BinPost>(events);
            sluggable_for_rust_laravel::observe::<DePage>(events);
            sluggable_for_rust_laravel::observe::<Code>(events);
            sluggable_for_rust_laravel::observe::<Ticket>(events);
        })
        .create()
}

fn app() -> Application {
    app_with(&[])
}

fn app_de() -> Application {
    app_with(&[("SLUGGABLE_SUPPORTED_LOCALES", "en,de")])
}

// A19: a cancelled `without_generation` must not leave generation off.
#[laravel::test(app = create)]
async fn a_cancelled_pause_does_not_leak(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _ = tokio::time::timeout(
        Duration::from_millis(10),
        SluggableManager.without_generation(tokio::time::sleep(Duration::from_secs(5))),
    )
    .await;
    let post = create!(Post {
        title: "Hello World",
        ..
    })
    .await?;
    assert_eq!(post.slug, "hello-world");
    Ok(())
}

// A19: a sibling future in the same request doesn't see the pause.
#[laravel::test(app = create)]
async fn a_sibling_future_does_not_see_the_pause(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ((), post) = tokio::join!(
        SluggableManager.without_generation(tokio::time::sleep(Duration::from_millis(200))),
        async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            create!(Post { title: "Sibling", .. }).await
        }
    );
    assert_eq!(post?.slug, "sibling");
    Ok(())
}

// B27: the pause and lock flags never sit in the hidden context, which travels into queued jobs.
#[laravel::test(app = create)]
async fn the_flags_do_not_ride_into_jobs(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (paused, unlocked) = SluggableManager
        .without_generation(SluggableManager.unlocked(async {
            (
                laravel::context::get_hidden::<serde_json::Value>("sluggable.without_generation"),
                laravel::context::get_hidden::<serde_json::Value>("sluggable.unlocked"),
            )
        }))
        .await;
    assert_eq!((paused, unlocked), (None, None));
    let flags = SluggableManager
        .without_generation(async {
            sluggable_for_rust_laravel::sluggable()
                .await
                .map(|api| api.is_generation_enabled())
        })
        .await?;
    assert!(!flags);
    Ok(())
}

// A20/B31: inside a transaction the retry runs in a savepoint (PostgreSQL aborts the whole
// transaction otherwise).
fn create_for_ddl() -> Application {
    common::create_for_ddl("sluggable_retry")
}

#[laravel::test(app = create_for_ddl)]
async fn the_retry_works_inside_a_transaction(app: Application) -> laravel::Result<()> {
    common::fresh(&app).await;
    SluggableManager.model::<Post>().indexes(false, None).await?;
    create!(Post { title: "Race", .. }).await?;
    let post = laravel::db::transaction(async |_| {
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
        Ok(post)
    })
    .await?;
    assert_eq!(post.slug, "race-2");
    assert_eq!(Post::query().count().await?, 2);
    Ok(())
}

#[laravel::input]
#[validate(anyone)]
pub struct FromInput {
    #[validate(required, UniqueSlug::<TeamPost>::new().scope_from_input(["team_id"]))]
    slug: String,
    team_id: Option<String>,
}

async fn from_input(Valid(_input): Valid<FromInput>) -> &'static str {
    "ok"
}

#[laravel::input]
#[validate(anyone)]
pub struct WithScope {
    #[validate(required, UniqueSlug::<TeamPost>::new().where_scope("team_id", "5"))]
    slug: String,
}

async fn with_scope(Valid(_input): Valid<WithScope>) -> &'static str {
    "ok"
}

fn create_rules() -> Application {
    configure()
        .with_routing(|routing, _| {
            routing.api(|route| {
                route.post("/from-input", from_input);
                route.post("/with-scope", with_scope);
            });
        })
        .create()
}

// A21/B30: a string scope value binds as the scope column's type (a 500 on PostgreSQL before).
#[laravel::test(app = create_rules)]
async fn string_scope_values_bind_as_the_column_type(app: Application) -> laravel::Result<()> {
    create!(TeamPost {
        title: "Shared",
        team_id: Some(5),
        ..
    })
    .await?;
    app.post("/api/from-input")
        .json(json!({"slug": "shared", "team_id": "5"}))
        .await
        .assert_invalid(&["slug"]);
    app.post("/api/from-input")
        .json(json!({"slug": "shared", "team_id": "6"}))
        .await
        .assert_ok();
    app.post("/api/from-input")
        .json(json!({"slug": "shared", "team_id": "not-a-number"}))
        .await
        .assert_ok();
    app.post("/api/with-scope")
        .json(json!({"slug": "shared"}))
        .await
        .assert_invalid(&["slug"]);
    Ok(())
}

// A22/B34: a dry run leaves no recorded reasons behind (they rode into every later job, and
// each lookup re-parsed them all).
#[laravel::test(app = create)]
async fn a_dry_run_leaves_no_reasons(app: Application) -> laravel::Result<()> {
    let _ = &app;
    SluggableManager
        .without_generation(async {
            for index in 0..30 {
                create!(Post {
                    title: format!("Title {index}"),
                    ..
                })
                .await?;
            }
            Ok::<(), laravel::Error>(())
        })
        .await?;
    let report = SluggableManager
        .model::<Post>()
        .regenerate(&RegenerateSlugsData {
            dry_run: true,
            ..RegenerateSlugsData::default()
        })
        .await?;
    assert_eq!(report.changed, 30);
    let left: Option<serde_json::Value> = laravel::context::get_hidden("sluggable.reasons");
    let empty = match &left {
        None | Some(serde_json::Value::Null) => true,
        Some(serde_json::Value::Array(entries)) => entries.is_empty(),
        Some(serde_json::Value::Object(entries)) => entries.is_empty(),
        Some(_) => false,
    };
    assert!(empty, "{left:?}");
    Ok(())
}

// A24: a digit-only route value is a key only for integer keys (PHP's `sluggableIsKeyShaped`).
#[laravel::test(app = app)]
async fn the_key_fallback_follows_the_key_type(app: Application) -> laravel::Result<()> {
    let _ = &app;
    create!(Code {
        id: "2024",
        title: "Year",
        ..
    })
    .await?;
    assert!(matches!(
        Code::resolve_route("2024").await,
        Err(SluggableError::NotFound { .. })
    ));
    assert_eq!(Code::resolve_route("year").await?.id, "2024");

    let ticket = create!(Ticket { title: "Desk", .. }).await?;
    assert!(matches!(
        Ticket::resolve_route("2024").await,
        Err(SluggableError::NotFound { .. })
    ));
    assert_eq!(Ticket::resolve_route(&ticket.id.to_string()).await?.slug, "desk");
    Ok(())
}

// B25: a locale-map slug transliterates with each locale's own language.
#[laravel::test(app = app_de)]
async fn locale_maps_transliterate_per_locale(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let page = create!(DePage {
        title: map([("de", "Über uns")]),
        ..
    })
    .await?;
    let slug = page.slug.map_or_else(LocaleMap::new, |slug| slug.0);
    assert_eq!(slug.get("de").map(String::as_str), Some("ueber-uns"));
    Ok(())
}

// B26: an unrelated update (and a recompute) keeps a suffixed slug whose base is unchanged.
#[laravel::test(app = app)]
async fn updates_do_not_churn_suffixed_slugs(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut first = create!(ChurnPost { title: "Chair", .. }).await?;
    let mut second = create!(ChurnPost { title: "Chair", .. }).await?;
    assert_eq!(second.slug, "chair-2");
    update!(first { title: "Table" }).await?;
    update!(second { published: true }).await?;
    assert_eq!(second.slug, "chair-2");

    // A recompute keeps `-3` while the bare base is still taken, even with `-2` free again.
    create!(ChurnPost { title: "Chair", .. }).await?;
    let mut third = create!(ChurnPost { title: "Chair", .. }).await?;
    assert_eq!(third.slug, "chair-3");
    second.delete().await?;
    let changes = SluggableManager
        .model::<ChurnPost>()
        .recompute(&mut third, None, None)
        .await?;
    assert!(changes.is_empty(), "{changes:?}");
    let changes = SluggableManager
        .model::<ChurnPost>()
        .regenerate_model(&mut third, None, None)
        .await?;
    assert!(changes.is_empty(), "{changes:?}");
    assert_eq!(third.slug, "chair-3");
    Ok(())
}

// B28 + B32: the definition's own history flag gates redirect and reuse, and history caps the
// slug at the 255 characters of `slug_history.slug`.
#[test]
fn the_definition_history_flag_gates_redirect_and_reuse() {
    let mut on = SluggableConfig::defaults();
    on.history = true;
    on.avoid_reuse = true;
    let off = SlugDefinition::<HistoryPost>::new(HistoryPost::slug)
        .from(HistoryPost::title)
        .keep_history(false)
        .resolve(&on)
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!((off.redirect_from_history, off.avoid_historical), (false, false));

    let mut config = SluggableConfig::defaults();
    config.history = false;
    let kept = SlugDefinition::<HistoryPost>::new(HistoryPost::slug)
        .from(HistoryPost::title)
        .keep_history(true)
        .resolve(&config)
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(kept.redirect_from_history);
    let ignored = SlugDefinition::<HistoryPost>::new(HistoryPost::slug)
        .from(HistoryPost::title)
        .redirect_from_history(true)
        .avoid_historical_slugs(true)
        .resolve(&config)
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
        (ignored.redirect_from_history, ignored.avoid_historical),
        (false, false)
    );

    let too_long = SlugDefinition::<HistoryPost>::new(HistoryPost::slug)
        .from(HistoryPost::title)
        .max_length(300)
        .keep_history(true)
        .resolve(&config);
    assert_eq!(
        too_long.err().map(|error| error.to_string()),
        Some(
            "The slug option [maxLength] is invalid: slug history stores at most 255 characters; lower maxLength or turn history off."
                .to_owned()
        )
    );
    assert!(
        SlugDefinition::<HistoryPost>::new(HistoryPost::slug)
            .from(HistoryPost::title)
            .max_length(300)
            .keep_history(false)
            .resolve(&config)
            .is_ok()
    );
}

// B29: a restore that re-suffixes reports `Restored`, not `Manual`.
#[laravel::test(app = app)]
async fn a_restore_reports_restored(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut first = create!(BinPost { title: "Bin", .. }).await?;
    update!(first {
        deleted_at: Some(laravel::now())
    })
    .await?;
    create!(BinPost { title: "Bin", .. }).await?;
    let events = event::fake().only::<SlugChanged>();
    update!(first { deleted_at: None }).await?;
    assert_eq!(first.slug, "bin-2");
    events.assert_dispatched_times::<SlugChanged>(1);
    events.assert_dispatched_where::<SlugChanged>(|event| {
        event.reason == ChangeReason::Restored && event.current == "bin-2"
    });
    Ok(())
}

async fn catch_all(Params(rest): Params<String>) -> laravel::Result<String> {
    let slug = rest.rsplit('/').next().unwrap_or_default().to_owned();
    Ok(HistoryPost::resolve_route(&slug).await?.title)
}

fn create_catch_all() -> Application {
    configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/{*rest}", catch_all);
            });
        })
        .create()
}

// B33: the moved-slug redirect never leaves the site.
#[laravel::test(app = create_catch_all)]
async fn the_redirect_stays_on_the_site(app: Application) -> laravel::Result<()> {
    let mut post = create!(HistoryPost { title: "Before", .. }).await?;
    update!(post { title: "After" }).await?;
    let response = app.get("//evil.example/before").await;
    let location = response.header("location").unwrap_or_default().to_owned();
    assert!(!location.starts_with("//"), "{location}");
    assert!(location.starts_with(&laravel::url::to("/")), "{location}");
    Ok(())
}

// Docs finding: a locale-map lookup finds its row however many rows share the slug in other
// locales.
#[laravel::test(app = create)]
async fn a_locale_lookup_is_not_capped(app: Application) -> laravel::Result<()> {
    let _ = &app;
    SluggableManager
        .without_generation(async {
            for _ in 0..120 {
                create!(common::Page {
                    title: map([("sk", "Shared")]),
                    slug: Some(map([("sk", "shared")])),
                    ..
                })
                .await?;
            }
            Ok::<(), laravel::Error>(())
        })
        .await?;
    let wanted = SluggableManager
        .without_generation(async {
            create!(common::Page {
                title: map([("en", "Shared")]),
                slug: Some(map([("en", "shared")])),
                ..
            })
            .await
        })
        .await?;
    let found = SluggableManager
        .model::<common::Page>()
        .find_by_slug("shared", None, None)
        .await?
        .map(|page| page.id);
    assert_eq!(found, Some(wanted.id));
    Ok(())
}

/// A post on a second connection.
#[model(table = "posts", morph = "second_post", connection = "second", hooks)]
pub struct SecondPost {
    pub id: i64,
    pub title: String,
    #[default]
    pub slug: String,
    pub deleted_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl sluggable_for_rust_laravel::SoftDeletable for SecondPost {}

impl Sluggable for SecondPost {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(SecondPost::slug).from(SecondPost::title)])
    }
}

impl Hooks for SecondPost {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }
}

// A23/B35: the slug indexes go on the model's own connection.
#[laravel::test(app = create)]
async fn indexes_go_on_the_model_connection(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let file = std::env::temp_dir().join(format!("sluggable-second-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&file);
    laravel::resolve::<laravel::db::DatabaseManager>()
        .await?
        .add_connection(
            "second",
            laravel::config::database::ConnectionConfig::new(format!("sqlite://{}?mode=rwc", file.display())),
        );
    let second = laravel::db::connection("second")?;
    second
        .schema()
        .create("posts", |table| {
            table.id();
            table.string("title");
            table.string("slug").default("");
            table.timestamps();
            table.soft_deletes();
        })
        .await?;
    let report = SluggableManager.model::<SecondPost>().indexes(false, None).await?;
    let name = report.created.first().cloned().unwrap_or_default();
    assert!(second.schema().has_index("posts", name.as_str()).await?, "{report:?}");
    assert!(
        !laravel::db::default_connection()?
            .schema()
            .has_index("posts", name.as_str())
            .await?
    );
    let _ = std::fs::remove_file(&file);
    Ok(())
}

// Docs finding: the PHP query scopes, as conditions.
#[laravel::test(app = create)]
async fn the_query_scopes_filter_by_slug(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let posts = SluggableManager.model::<Post>();
    let hello = create!(Post { title: "Hello", .. }).await?;
    let world = create!(Post { title: "World", .. }).await?;
    let found = Post::query()
        .filter(posts.where_slug("hello", None, None).await?)
        .get()
        .await?;
    assert_eq!(found.iter().map(|post| post.id).collect::<Vec<_>>(), [hello.id]);
    let found = Post::query()
        .filter(posts.where_slug_in(["hello", "world"], None, None).await?)
        .count()
        .await?;
    assert_eq!(found, 2);
    let any = posts.where_slug_in_any_locale("world", None).await?;
    assert_eq!(
        Post::query().filter(any).first().await?.map(|post| post.id),
        Some(world.id)
    );
    assert!(matches!(
        posts.where_slug("hello", None, Some("sk")).await,
        Err(SluggableError::InvalidDefinition { .. })
    ));

    let pages = SluggableManager.model::<common::Page>();
    let sk = SluggableManager
        .without_generation(async {
            create!(common::Page {
                title: map([("sk", "O nás")]),
                slug: Some(map([("sk", "o-nas")])),
                ..
            })
            .await
        })
        .await?;
    let en = SluggableManager
        .without_generation(async {
            create!(common::Page {
                title: map([("en", "O nás")]),
                slug: Some(map([("en", "o-nas")])),
                ..
            })
            .await
        })
        .await?;
    let only_sk = pages.where_slug("o-nas", None, Some("sk")).await?;
    assert_eq!(
        common::Page::query()
            .filter(only_sk)
            .get()
            .await?
            .iter()
            .map(|page| page.id)
            .collect::<Vec<_>>(),
        [sk.id]
    );
    let chain = pages.where_slug("o-nas", None, None).await?;
    let ids: Vec<i64> = common::Page::query()
        .filter(chain)
        .get()
        .await?
        .iter()
        .map(|page| page.id)
        .collect();
    assert!(ids.contains(&en.id), "{ids:?}");
    let any = pages.where_slug_in_any_locale("o-nas", None).await?;
    let mut rows = common::Page::query().filter(any).get().await?;
    assert_eq!(rows.len(), 2);
    pages.order_by_slug_preference(&mut rows, "o-nas", None).await?;
    assert_eq!(rows.first().map(|page| page.id), Some(en.id));
    assert!(pages.where_slug("o-nas", None, Some("EN!")).await.is_err());
    Ok(())
}

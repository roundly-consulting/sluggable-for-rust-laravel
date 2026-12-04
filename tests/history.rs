//! History, route resolution with redirects, events and pruning.

mod common;

use common::{HistoryPost, Post, configure, create};
use laravel::event;
use laravel::model::{create, update};
use laravel::routing::Params;
use laravel::testing::prelude::*;
use sluggable_for_rust_laravel::{
    ChangeReason, SlugChanged, SlugHistory, Sluggable, SluggableApi, SluggableError, SluggableManager,
};

async fn show(Params(slug): Params<String>) -> laravel::Result<String> {
    Ok(HistoryPost::resolve_route(&slug).await?.title)
}

fn create_with_routes() -> Application {
    configure()
        .with_envs([("SLUGGABLE_HISTORY_PRUNE_DAYS", "30")])
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/posts/{post}", show);
                route.post("/posts/{post}", show);
            });
        })
        .create()
}

#[laravel::test(app = create)]
async fn a_changed_source_moves_the_slug_and_keeps_the_old_one(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut post = create!(HistoryPost { title: "Old Title", .. }).await?;
    update!(post { title: "New Title" }).await?;
    assert_eq!(post.slug, "new-title");
    let entries = SlugHistory::query().get().await?;
    assert_eq!(entries.len(), 1);
    assert_eq!(
        (entries[0].sluggable_type.as_str(), entries[0].slug.as_str()),
        ("history_post", "old-title")
    );

    let slugs = SluggableManager.model::<HistoryPost>();
    assert_eq!(
        slugs
            .find_in_history("old-title", None, None)
            .await?
            .map(|found| found.id),
        Some(post.id)
    );
    let moved = HistoryPost::resolve_route("old-title").await.unwrap_err();
    assert!(
        matches!(moved, SluggableError::Moved { ref current, status: 301, .. } if current == "new-title"),
        "{moved}"
    );

    // Taking the old slug back removes its entry and records the replaced one.
    update!(post { title: "Old Title" }).await?;
    assert_eq!(post.slug, "old-title");
    let slugs: Vec<String> = SlugHistory::query()
        .get()
        .await?
        .into_iter()
        .map(|entry| entry.slug)
        .collect();
    assert_eq!(slugs, vec!["new-title".to_owned()]);
    Ok(())
}

#[laravel::test(app = create)]
async fn other_models_never_take_a_historical_slug(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut first = create!(HistoryPost { title: "Shared", .. }).await?;
    update!(first { title: "Renamed" }).await?;
    let second = create!(HistoryPost { title: "Shared", .. }).await?;
    assert_eq!(second.slug, "shared");
    let found = HistoryPost::find_by_slug("shared").await?;
    assert_eq!(found.map(|post| post.id), Some(second.id));
    Ok(())
}

#[laravel::test(app = create)]
async fn deleting_the_model_drops_its_history(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut post = create!(HistoryPost { title: "One", .. }).await?;
    update!(post { title: "Two" }).await?;
    assert_eq!(SlugHistory::query().count().await?, 1);
    post.delete().await?;
    assert_eq!(SlugHistory::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = create_with_routes)]
async fn an_old_slug_redirects_to_the_current_one(app: Application) -> laravel::Result<()> {
    let mut post = create!(HistoryPost { title: "Before", .. }).await?;
    update!(post { title: "After" }).await?;

    app.get("/posts/after").await.assert_ok().assert_see("After");
    app.get("/posts/before?ref=mail")
        .await
        .assert_status(301)
        .assert_redirect_to("/posts/after?ref=mail");
    app.post("/posts/before").await.assert_status(404);
    app.get("/posts/unknown").await.assert_status(404);
    app.get(format!("/posts/{}", post.id))
        .await
        .assert_ok()
        .assert_see("After");
    Ok(())
}

#[laravel::test(app = create)]
async fn soft_deleted_models_do_not_resolve(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut post = create!(HistoryPost { title: "Gone", .. }).await?;
    update!(post {
        deleted_at: Some(laravel::now())
    })
    .await?;
    assert!(HistoryPost::find_by_slug("gone").await?.is_none());
    assert!(matches!(
        HistoryPost::find_by_slug_or_fail("gone").await,
        Err(SluggableError::NotFound { .. })
    ));
    Ok(())
}

#[laravel::test(app = create)]
async fn slug_changes_are_dispatched_with_their_reason(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = event::fake().only::<SlugChanged>();
    let mut post = create!(Post { title: "Evented", .. }).await?;
    update!(post { slug: "by-hand" }).await?;
    events.assert_dispatched_times::<SlugChanged>(2);
    events.assert_dispatched_where::<SlugChanged>(|event| {
        event.reason == ChangeReason::Generated && event.previous.is_none() && event.current == "evented"
    });
    events.assert_dispatched_where::<SlugChanged>(|event| {
        event.reason == ChangeReason::Manual
            && event.previous.as_deref() == Some("evented")
            && event.model.kind == "post"
    });
    Ok(())
}

#[laravel::test(app = create_with_routes)]
async fn old_entries_are_pruned(app: Application) -> laravel::Result<()> {
    let mut post = create!(HistoryPost { title: "Ancient", .. }).await?;
    update!(post { title: "Recent" }).await?;
    assert_eq!(SluggableManager.prune_history().await?, 0);
    app.travel(31.days());
    assert_eq!(SluggableManager.prune_history().await?, 1);
    Ok(())
}

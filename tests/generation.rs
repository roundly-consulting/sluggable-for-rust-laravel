//! Generation on create and update, uniqueness, scopes, locks and locale maps.

mod common;

use common::{LockedPost, Page, Post, TeamPost, create, map};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use sluggable_for_rust_laravel::{SluggableError, SluggableManager};

#[laravel::test(app = create)]
async fn a_create_gets_a_slug_from_its_source(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let post = create!(Post {
        title: "Hello World",
        ..
    })
    .await?;
    assert_eq!(post.slug, "hello-world");
    Ok(())
}

#[laravel::test(app = create)]
async fn colliding_slugs_get_sequential_suffixes(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let first = create!(Post { title: "Hello", .. }).await?;
    let second = create!(Post { title: "Hello", .. }).await?;
    let third = create!(Post { title: "Hello", .. }).await?;
    assert_eq!(
        (first.slug.as_str(), second.slug.as_str(), third.slug.as_str()),
        ("hello", "hello-2", "hello-3")
    );
    Ok(())
}

#[laravel::test(app = create)]
async fn a_slug_given_by_hand_is_normalized(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let post = create!(Post {
        title: "Ignored",
        slug: "Žltý Kôň",
        ..
    })
    .await?;
    assert_eq!(post.slug, "zlty-kon");
    Ok(())
}

#[laravel::test(app = create)]
async fn an_update_keeps_a_filled_slug_by_default(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut post = create!(Post { title: "First", .. }).await?;
    update!(post { title: "Second" }).await?;
    assert_eq!(post.slug, "first");
    Ok(())
}

#[laravel::test(app = create)]
async fn scoped_slugs_repeat_across_scopes(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let one = create!(TeamPost {
        title: "Same",
        team_id: Some(1),
        ..
    })
    .await?;
    let two = create!(TeamPost {
        title: "Same",
        team_id: Some(2),
        ..
    })
    .await?;
    let three = create!(TeamPost {
        title: "Same",
        team_id: Some(1),
        ..
    })
    .await?;
    assert_eq!(
        (one.slug.as_str(), two.slug.as_str(), three.slug.as_str()),
        ("same", "same", "same-2")
    );
    let long = create!(TeamPost {
        title: "A title much longer than twenty characters",
        team_id: None,
        ..
    })
    .await?;
    assert!(long.slug.chars().count() <= 20, "{}", long.slug);
    Ok(())
}

#[laravel::test(app = create)]
async fn a_locked_slug_refuses_to_change(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut post = create!(LockedPost { title: "Draft", .. }).await?;
    update!(post { title: "Renamed" }).await?;
    assert_eq!(post.slug, "renamed");
    update!(post { published: true }).await?;
    let error = update!(post { slug: "hand-made" }).await.unwrap_err();
    assert!(error.to_string().contains("locked"), "{error}");

    let mut post = LockedPost::find_or_fail(post.id).await?;
    SluggableManager
        .unlocked(async { update!(post { slug: "hand-made" }).await })
        .await?;
    assert_eq!(post.slug, "hand-made");
    Ok(())
}

#[laravel::test(app = create)]
async fn without_generation_writes_nothing(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let post = SluggableManager
        .without_generation(async { create!(Post { title: "Seeded", .. }).await })
        .await?;
    assert_eq!(post.slug, "");
    Ok(())
}

#[laravel::test(app = create)]
async fn locale_maps_get_one_slug_per_locale(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let page = create!(Page {
        title: map([("en", "Green Tea"), ("sk", "Zelený čaj")]),
        ..
    })
    .await?;
    assert_eq!(page.slug, Some(map([("en", "green-tea"), ("sk", "zeleny-caj")])));
    let other = create!(Page {
        title: map([("en", "Green Tea")]),
        ..
    })
    .await?;
    assert_eq!(other.slug, Some(map([("en", "green-tea-2")])));

    let found = SluggableManager
        .model::<Page>()
        .find_by_slug("zeleny-caj", None, None)
        .await?;
    assert_eq!(found.map(|page| page.id), Some(page.id));
    let missing = SluggableManager
        .model::<Page>()
        .find_by_slug("zeleny-caj", None, Some("en"))
        .await?;
    assert!(missing.is_none());
    Ok(())
}

#[laravel::test(app = create)]
async fn manager_lookups_and_generation(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let post = create!(Post { title: "Lookup", .. }).await?;
    let slugs = SluggableManager.model::<Post>();
    assert_eq!(slugs.find_by_slug_or_fail("lookup", None, None).await?.id, post.id);
    assert!(matches!(
        slugs.find_by_slug_or_fail("nope", None, None).await,
        Err(SluggableError::NotFound { .. })
    ));
    assert_eq!(slugs.generate(&post, true, None, None).await?, "lookup");
    assert_eq!(slugs.generate(&post, false, None, None).await?, "lookup-2");
    assert_eq!(slugs.current_slug(&post, None).await?.as_deref(), Some("lookup"));
    assert!(slugs.slug_map(&post, None)?.is_empty());
    Ok(())
}

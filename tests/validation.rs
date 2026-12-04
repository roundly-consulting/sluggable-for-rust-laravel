//! The validation rules.

#![allow(missing_docs)] // Host-style fixture types.

mod common;

use common::{Page, Post, TeamPost, configure, map};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::validation::Valid;
use serde_json::json;
use sluggable_for_rust_laravel::{UniqueSlug, ValidSlug};

#[laravel::input]
#[validate(anyone)]
pub struct StorePost {
    #[validate(required, ValidSlug::new("-", 20, false, true, ["admin"]), UniqueSlug::<Post>::new())]
    slug: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct StoreTeamPost {
    #[validate(required, UniqueSlug::<TeamPost>::new().column("slug").scope_from_input(["team_id"]))]
    slug: String,
    team_id: i64,
}

#[laravel::input]
#[validate(anyone)]
pub struct StorePage {
    #[validate(required, UniqueSlug::<Page>::new())]
    slug: std::collections::BTreeMap<String, String>,
}

async fn store_post(Valid(_input): Valid<StorePost>) -> &'static str {
    "ok"
}

async fn store_team_post(Valid(_input): Valid<StoreTeamPost>) -> &'static str {
    "ok"
}

async fn store_page(Valid(_input): Valid<StorePage>) -> &'static str {
    "ok"
}

fn create() -> Application {
    configure()
        .with_routing(|routing, _| {
            routing.api(|route| {
                route.post("/posts", store_post);
                route.post("/team-posts", store_team_post);
                route.post("/pages", store_page);
            });
        })
        .create()
}

#[laravel::test(app = create)]
async fn the_format_rule_rejects_what_the_package_would_not_write(app: Application) -> laravel::Result<()> {
    app.post("/api/posts")
        .json(json!({"slug": "fine-slug"}))
        .await
        .assert_ok();
    for (slug, message) in [
        ("Not A Slug", "valid slug"),
        ("admin", "reserved"),
        ("a-slug-far-longer-than-twenty", "longer than 20"),
    ] {
        app.post("/api/posts")
            .json(json!({"slug": slug}))
            .await
            .assert_unprocessable()
            .assert_invalid_messages(&[("slug", message)]);
    }
    Ok(())
}

#[laravel::test(app = create)]
async fn the_unique_rule_sees_existing_slugs(app: Application) -> laravel::Result<()> {
    create!(Post { title: "Taken", .. }).await?;
    app.post("/api/posts")
        .json(json!({"slug": "taken"}))
        .await
        .assert_invalid_messages(&[("slug", "already been taken")]);

    create!(TeamPost {
        title: "Team",
        team_id: Some(1),
        ..
    })
    .await?;
    app.post("/api/team-posts")
        .json(json!({"slug": "team", "team_id": 2}))
        .await
        .assert_ok();
    app.post("/api/team-posts")
        .json(json!({"slug": "team", "team_id": 1}))
        .await
        .assert_unprocessable();

    create!(Page {
        title: map([("en", "Home")]),
        ..
    })
    .await?;
    app.post("/api/pages")
        .json(json!({"slug": {"en": "about", "sk": "home"}}))
        .await
        .assert_ok();
    app.post("/api/pages")
        .json(json!({"slug": {"en": "home"}}))
        .await
        .assert_invalid_messages(&[("slug", "(en)")]);
    Ok(())
}

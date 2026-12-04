//! The validation rules beyond the basic cases.

#![allow(missing_docs)] // Host-style input types.

mod common;
#[path = "common/pages.rs"]
mod pages;

use common::{Post, TeamPost, configure, map};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::validation::Valid;
use pages::PerLocale;
use serde_json::json;
use sluggable_for_rust_laravel::{SluggableError, UniqueSlug, ValidSlug};

#[laravel::input]
#[validate(anyone)]
pub struct Many {
    #[validate(required, ValidSlug::default())]
    slugs: Vec<String>,
    #[validate(ValidSlug::of::<Post>(None).unwrap())]
    map: Option<std::collections::BTreeMap<String, String>>,
}

#[laravel::input]
#[validate(anyone)]
pub struct Edit {
    #[validate(required, UniqueSlug::<Post>::new().ignore(1))]
    slug: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct TeamFixed {
    #[validate(required, UniqueSlug::<TeamPost>::new().where_scope("team_id", 1))]
    slug: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct TeamUnscoped {
    #[validate(required, UniqueSlug::<TeamPost>::new())]
    slug: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct Localized {
    #[validate(required, UniqueSlug::<PerLocale>::new().locale("sk").unwrap())]
    slug: String,
}

macro_rules! handler {
    ($name:ident, $input:ty) => {
        async fn $name(Valid(_input): Valid<$input>) -> &'static str {
            "ok"
        }
    };
}

handler!(many, Many);
handler!(edit, Edit);
handler!(team_fixed, TeamFixed);
handler!(team_unscoped, TeamUnscoped);
handler!(localized, Localized);

fn create() -> Application {
    configure()
        .with_routing(|routing, _| {
            routing.api(|route| {
                route.post("/many", many);
                route.post("/edit", edit);
                route.post("/team-fixed", team_fixed);
                route.post("/team-unscoped", team_unscoped);
                route.post("/localized", localized);
            });
        })
        .create()
}

#[laravel::test(app = create)]
async fn lists_and_maps_are_checked_item_by_item(app: Application) -> laravel::Result<()> {
    app.post("/api/many")
        .json(json!({"slugs": ["a", "b-c"], "map": {"en": "fine"}}))
        .await
        .assert_ok();
    app.post("/api/many")
        .json(json!({"slugs": ["a", "B C"]}))
        .await
        .assert_invalid(&["slugs"]);
    app.post("/api/many")
        .json(json!({"slugs": ["a"], "map": {"en": "Not Fine"}}))
        .await
        .assert_invalid(&["map"]);
    Ok(())
}

#[laravel::test(app = create)]
async fn ignored_rows_scopes_and_locales(app: Application) -> laravel::Result<()> {
    let first = create!(Post { title: "Mine", .. }).await?;
    assert_eq!(first.id, 1);
    app.post("/api/edit").json(json!({"slug": "mine"})).await.assert_ok();
    create!(Post { title: "Theirs", .. }).await?;
    app.post("/api/edit")
        .json(json!({"slug": "theirs"}))
        .await
        .assert_invalid(&["slug"]);

    create!(TeamPost {
        title: "Team",
        team_id: Some(1),
        ..
    })
    .await?;
    app.post("/api/team-fixed")
        .json(json!({"slug": "team"}))
        .await
        .assert_invalid(&["slug"]);
    app.post("/api/team-fixed")
        .json(json!({"slug": "free"}))
        .await
        .assert_ok();
    app.post("/api/team-unscoped")
        .json(json!({"slug": "team"}))
        .await
        .assert_internal_server_error();

    create!(PerLocale {
        title: map([("en", "Home"), ("sk", "Domov")]),
        ..
    })
    .await?;
    app.post("/api/localized")
        .json(json!({"slug": "domov"}))
        .await
        .assert_invalid(&["slug"]);
    app.post("/api/localized")
        .json(json!({"slug": "home"}))
        .await
        .assert_ok();
    Ok(())
}

#[test]
fn a_rule_locale_must_be_a_locale() {
    assert!(matches!(
        UniqueSlug::<Post>::new().locale("no locale"),
        Err(SluggableError::InvalidLocale(_))
    ));
    let rule = UniqueSlug::<TeamPost>::new()
        .column("slug")
        .where_scope("team_id", "1")
        .where_scope("x", 1_i64);
    assert!(format!("{rule:?}").contains("team_post"));
}

#[laravel::input]
#[validate(anyone)]
pub struct FromInput {
    #[validate(required, UniqueSlug::<TeamPost>::new().scope_from_input(["team_id"]))]
    slug: String,
    team_id: Option<i64>,
}

#[laravel::input]
#[validate(anyone)]
pub struct Unicode {
    #[validate(required, ValidSlug::new("_", 30, true, false, Vec::<String>::new()))]
    slug: String,
}

handler!(from_input, FromInput);
handler!(unicode, Unicode);

fn create_more() -> Application {
    configure()
        .with_routing(|routing, _| {
            routing.api(|route| {
                route.post("/from-input", from_input);
                route.post("/unicode", unicode);
            });
        })
        .create()
}

#[laravel::test(app = create_more)]
async fn scope_values_come_from_the_input_or_null(app: Application) -> laravel::Result<()> {
    create!(TeamPost {
        title: "Shared",
        team_id: None,
        ..
    })
    .await?;
    app.post("/api/from-input")
        .json(json!({"slug": "shared", "team_id": null}))
        .await
        .assert_invalid(&["slug"]);
    app.post("/api/from-input")
        .json(json!({"slug": "shared", "team_id": 5}))
        .await
        .assert_ok();
    app.post("/api/from-input")
        .json(json!({"slug": "shared"}))
        .await
        .assert_internal_server_error();
    app.post("/api/unicode")
        .json(json!({"slug": "Čaj_Čaj"}))
        .await
        .assert_ok();
    app.post("/api/unicode")
        .json(json!({"slug": "Čaj-Čaj"}))
        .await
        .assert_invalid(&["slug"]);
    Ok(())
}

#[laravel::test(app = create_more)]
async fn rules_built_from_models(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let team = create!(TeamPost {
        title: "Owned",
        team_id: Some(9),
        ..
    })
    .await?;
    let within = UniqueSlug::<TeamPost>::new().within(&team);
    let ignoring = UniqueSlug::<TeamPost>::new().ignore_model(&team);
    assert!(format!("{within:?}").contains("UniqueSlug") && format!("{ignoring:?}").contains("UniqueSlug"));
    assert!(ValidSlug::of::<Post>(Some("missing")).is_err());
    let _ = sluggable_for_rust_laravel::ScopeValue::from(String::from("x"));
    Ok(())
}

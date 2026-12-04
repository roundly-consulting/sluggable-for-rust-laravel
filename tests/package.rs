//! The crate follows the package rules.

mod common;

use common::{Post, create};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use sluggable_for_rust_laravel::{SlugChanged, SluggableError, sluggable};

const DIR: &str = env!("CARGO_MANIFEST_DIR");

#[test]
fn runtime_dependencies_follow_the_policy() {
    testing_for_rust_laravel::deps::assert_runtime_deps_allowed(DIR, &["async-trait"]);
}

#[test]
fn the_manifest_keeps_the_package_rules() {
    testing_for_rust_laravel::manifest::assert_manifest_conforms(DIR);
}

#[test]
fn every_language_has_the_same_lines() {
    testing_for_rust_laravel::lang::assert_locales_match(DIR, &["en", "sk"]);
}

#[test]
fn the_manager_reaches_every_action() {
    testing_for_rust_laravel::api::assert_manager_reaches_every_action(DIR, 11);
}

#[laravel::test(app = create)]
async fn the_history_table_matches_the_php_schema(app: Application) -> laravel::Result<()> {
    let _ = &app;
    // The golden is the PHP twin's SQLite schema; the PostgreSQL leg checks behaviour only.
    if laravel::db::default_connection()?.driver() != laravel::db::Driver::Sqlite {
        return Ok(());
    }
    testing_for_rust_laravel::schema::assert_matches_golden(DIR, "contract/schema.sqlite.json", &["slug_history"]).await
}

#[laravel::test(app = create)]
async fn events_carry_no_class_names(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = laravel::event::fake().only::<SlugChanged>();
    let mut post = create!(Post { title: "Wire", .. }).await?;
    update!(post { slug: "wired" }).await?;
    events.assert_dispatched_where::<SlugChanged>(|event| {
        let wire = serde_json::to_value(event).unwrap();
        testing_for_rust_laravel::json::assert_no_class_names(&wire);
        wire["model"]["type"] == "post"
    });
    Ok(())
}

#[laravel::test(app = create)]
async fn the_helper_resolves_the_manager(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = sluggable().await?;
    assert_eq!(api.slugify("Ahoj Svet", None, None)?, "ahoj-svet");
    assert_eq!(api.slugify("Grüße", Some("de"), Some("_"))?, "gruesse");
    assert!(matches!(
        api.slugify("x", None, Some("/")),
        Err(SluggableError::InvalidDefinition(_))
    ));
    assert!(api.is_generation_enabled());
    assert!(!api.is_unlocked());
    assert_eq!(api.locales().await.supported(), ["en", "sk"]);
    Ok(())
}

#[laravel::test(app = create)]
#[allow(clippy::unused_async)] // The test macro needs an async fn.
async fn the_messages_are_translated(app: Application) -> laravel::Result<()> {
    let _ = &app;
    package_toolkit_for_rust_laravel::locale::set("sk");
    let error = SluggableError::Locked {
        model: "post".to_owned(),
        column: "slug".to_owned(),
        locale: None,
    };
    assert!(!error.to_string().contains("locked and cannot"), "{error}");
    Ok(())
}

//! Final fleet sweep: no panics outside an app, canonical route keys.

#![allow(missing_docs)] // Host-style fixtures.

mod common;

use common::{HistoryPost, create};
use laravel::model::create;
use laravel::testing::prelude::*;
use sluggable_for_rust_laravel::{ModelSlugs, Sluggable, SluggableApi, SluggableError, SluggableManager};

#[tokio::test]
async fn outside_an_application_the_api_is_an_error_not_a_panic() {
    let error = sluggable_for_rust_laravel::sluggable()
        .await
        .err()
        .map(|error| error.to_string());
    assert!(
        error.is_some_and(|error| error.contains("needs a running Laravel Rust application")),
        "the helper resolved outside an app"
    );
    assert!(matches!(
        ModelSlugs::<HistoryPost>::new().find_by_slug("x", None, None).await,
        Err(SluggableError::Framework(_))
    ));
    assert!(matches!(
        HistoryPost::resolve_route("x").await,
        Err(SluggableError::Framework(_))
    ));
    assert!(matches!(
        SluggableManager.prune_history().await,
        Err(SluggableError::Framework(_))
    ));
    // Pure helpers keep working with the default settings.
    assert_eq!(
        SluggableManager.slugify("Hello World", None, None).ok().as_deref(),
        Some("hello-world")
    );
}

#[laravel::test(app = create)]
async fn the_key_fallback_takes_canonical_keys_only(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let post = create!(HistoryPost { title: "Hello", .. }).await?;
    assert_eq!(post.id, 1);
    assert_eq!(HistoryPost::resolve_route("1").await?.id, 1);
    for alias in ["01", "+1", " 1", "1 ", "-1"] {
        assert!(
            matches!(
                HistoryPost::resolve_route(alias).await,
                Err(SluggableError::NotFound { .. })
            ),
            "{alias:?} bound row 1"
        );
    }
    Ok(())
}

// `SLUGGABLE_KEY_TYPE` must be the type this build stores: `uuid`/`ulid` need their feature.
#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
#[laravel::test]
async fn a_key_type_this_build_cant_store_stops_the_boot() {
    for value in ["uuid", "ulid"] {
        let app = common::configure().with_envs([("SLUGGABLE_KEY_TYPE", value)]).create();
        let error = app.boot().await.err().map(|error| error.to_string());
        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains("SLUGGABLE_KEY_TYPE") && error.contains("expected bigint")),
            "{value}: {error:?}"
        );
    }
    let app = common::configure()
        .with_envs([("SLUGGABLE_KEY_TYPE", "bigint")])
        .create();
    assert!(app.boot().await.is_ok());
    assert_eq!(sluggable_for_rust_laravel::history_key_type(), "bigint");
}

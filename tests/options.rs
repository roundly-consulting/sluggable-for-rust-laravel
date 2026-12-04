//! The definition options, one fixture model each (`common/options.rs`).

#![allow(missing_docs)] // Host-style fixtures.

mod common;
#[path = "common/options.rs"]
mod options;

use laravel::model::{Changes, Draft, Hooks, model};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use options::*;
use sluggable_for_rust_laravel::{SlugDefinition, SlugOptions, Sluggable};
use sluggable_for_rust_laravel::{SluggableError, SluggableManager};

fn create() -> Application {
    common::configure()
        .with_events(|events, _| {
            sluggable_for_rust_laravel::observe::<TwoSources>(events);
            sluggable_for_rust_laravel::observe::<Historic>(events);
        })
        .create()
}

#[laravel::test(app = create)]
async fn affixes_separators_and_word_limits(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let post = create!(Affixed {
        title: "One two three four",
        ..
    })
    .await?;
    assert_eq!(post.slug, "news_one_two_2026");
    let again = create!(Affixed {
        title: "One two three four",
        ..
    })
    .await?;
    assert_eq!(again.slug, "news_one_two_2026_2");
    Ok(())
}

#[laravel::test(app = create)]
async fn strict_manual_slugs_are_checked_not_changed(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let post = create!(Strict {
        title: "x",
        slug: "Kept_As-Is",
        ..
    })
    .await?;
    assert_eq!(post.slug, "Kept_As-Is");
    let taken = create!(Strict {
        title: "x",
        slug: "Kept_As-Is",
        ..
    })
    .await
    .unwrap_err();
    assert!(taken.to_string().contains("already taken"), "{taken}");
    let long = create!(Strict {
        title: "x",
        slug: "much-too-long-for-twelve",
        ..
    })
    .await
    .unwrap_err();
    assert!(long.to_string().contains("12"), "{long}");
    let unsafe_value = create!(Strict {
        title: "x",
        slug: "a/b",
        ..
    })
    .await
    .unwrap_err();
    assert!(unsafe_value.to_string().contains("whitespace"), "{unsafe_value}");
    Ok(())
}

#[laravel::test(app = create)]
async fn verbatim_manual_slugs_keep_their_text_but_get_suffixes(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let one = create!(Verbatim {
        title: "x",
        slug: "Hand_Made",
        ..
    })
    .await?;
    let two = create!(Verbatim {
        title: "x",
        slug: "Hand_Made",
        ..
    })
    .await?;
    assert_eq!((one.slug.as_str(), two.slug.as_str()), ("Hand_Made", "Hand_Made-2"));
    let mut one = one;
    update!(one { title: "changed" }).await?;
    assert_eq!(one.slug, "Hand_Made");
    Ok(())
}

#[laravel::test(app = create)]
async fn empty_sources_follow_the_policy(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let skipped = create!(Skipping { title: "!!!", .. }).await?;
    assert_eq!(skipped.slug, "");
    let mut skipped = skipped;
    update!(skipped { title: "Now Named" }).await?;
    assert_eq!(skipped.slug, "now-named");

    let failed = create!(Failing { title: "", .. }).await.unwrap_err();
    assert!(failed.to_string().contains("empty"), "{failed}");

    let random = create!(RandomEmpty { title: "", .. }).await?;
    assert_eq!(random.slug.chars().count(), 6);
    assert!(random.slug.chars().all(|char| char.is_ascii_alphanumeric()));
    Ok(())
}

#[laravel::test(app = create)]
async fn suffix_strategies(app: Application) -> laravel::Result<()> {
    let _ = &app;
    create!(RandomSuffix { title: "Same", .. }).await?;
    let random = create!(RandomSuffix { title: "Same", .. }).await?;
    assert!(
        random.slug.starts_with("same-") && random.slug.len() == "same-".len() + 5,
        "{}",
        random.slug
    );

    create!(CustomSuffix { title: "Custom", .. }).await?;
    assert_eq!(create!(CustomSuffix { title: "Custom", .. }).await?.slug, "custom-v1");
    assert_eq!(create!(CustomSuffix { title: "Custom", .. }).await?.slug, "custom-v2");

    create!(Sequential { title: "Counted", .. }).await?;
    assert_eq!(create!(Sequential { title: "Counted", .. }).await?.slug, "counted-10");
    assert_eq!(create!(Sequential { title: "Admin", .. }).await?.slug, "admin-10");
    Ok(())
}

#[laravel::test(app = create)]
async fn formats_and_languages(app: Application) -> laravel::Result<()> {
    let _ = &app;
    assert_eq!(create!(NotUnique { title: "Čaj Čaj", .. }).await?.slug, "Čaj-Čaj");
    assert_eq!(create!(NotUnique { title: "Čaj Čaj", .. }).await?.slug, "Čaj-Čaj");
    assert_eq!(create!(Custom { title: "four", .. }).await?.slug, "custom-4");
    let mut german = create!(German { title: "Grüße", .. }).await?;
    assert_eq!(german.slug, "gruesse");
    update!(german { title: "Größe" }).await?;
    assert_eq!(german.slug, "groesse");
    assert_eq!(
        create!(Computed {
            title: "Ahoj",
            team_id: Some(7),
            ..
        })
        .await?
        .slug,
        "ahoj-7"
    );
    assert_eq!(
        create!(TwoSources {
            title: "Two",
            team_id: Some(3),
            ..
        })
        .await?
        .slug,
        "two-3"
    );
    Ok(())
}

#[laravel::test(app = create)]
async fn update_policies_and_locks(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut immutable = create!(Immutable { title: "Fixed", .. }).await?;
    update!(immutable { title: "Moved" }).await?;
    assert_eq!(immutable.slug, "fixed");

    let mut locked = create!(Locked { title: "Locked", .. }).await?;
    update!(locked { title: "Other" }).await?;
    assert_eq!(locked.slug, "locked");
    assert!(matches!(
        SluggableManager.model::<Locked>().regenerate_model(&mut locked, None, None).await,
        Ok(changes) if changes.is_empty()
    ));
    let error = update!(locked { slug: "manual" }).await.unwrap_err();
    assert!(error.to_string().contains("locked"), "{error}");

    let skipped = create!(Skipped {
        title: "Skip",
        published: true,
        ..
    })
    .await?;
    assert_eq!(skipped.slug, "");
    Ok(())
}

#[laravel::test(app = create)]
async fn trashed_rows_free_their_slugs_and_restores_resolve_clashes(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut first = create!(Trashed { title: "Bin", .. }).await?;
    update!(first {
        deleted_at: Some(laravel::now())
    })
    .await?;
    let second = create!(Trashed { title: "Bin", .. }).await?;
    assert_eq!(second.slug, "bin");
    update!(first { deleted_at: None }).await?;
    assert_eq!(first.slug, "bin-2");
    Ok(())
}

#[laravel::test(app = create)]
async fn closure_scopes_limit_uniqueness(app: Application) -> laravel::Result<()> {
    let _ = &app;
    assert_eq!(
        create!(Scoped {
            title: "Mine",
            team_id: Some(1),
            ..
        })
        .await?
        .slug,
        "mine"
    );
    assert_eq!(
        create!(Scoped {
            title: "Mine",
            team_id: Some(2),
            ..
        })
        .await?
        .slug,
        "mine"
    );
    assert_eq!(
        create!(Scoped {
            title: "Mine",
            team_id: Some(1),
            ..
        })
        .await?
        .slug,
        "mine-2"
    );
    let indexes = SluggableManager.model::<Scoped>().indexes(true, None).await?;
    assert!(indexes.created.is_empty(), "a closure scope has no index");
    Ok(())
}

#[laravel::test(app = create)]
async fn unknown_columns_and_bad_definitions_are_rejected(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let slugs = SluggableManager.model::<Affixed>();
    assert!(matches!(
        slugs.definition(Some("nope")),
        Err(SluggableError::InvalidDefinition(_))
    ));
    let post = create!(Affixed { title: "Any", .. }).await?;
    assert!(matches!(
        slugs.generate(&post, true, None, Some("en")).await,
        Err(SluggableError::InvalidDefinition(_))
    ));
    Ok(())
}

#[laravel::test(app = create)]
async fn a_strict_restore_into_a_taken_slug_fails(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut first = create!(StrictTrashed {
        title: "Bin",
        slug: "bin",
        ..
    })
    .await?;
    update!(first {
        deleted_at: Some(laravel::now())
    })
    .await?;
    create!(StrictTrashed {
        title: "Bin",
        slug: "bin",
        ..
    })
    .await?;
    let error = update!(first { deleted_at: None }).await.unwrap_err();
    assert!(error.to_string().contains("already taken"), "{error}");
    Ok(())
}

#[laravel::test(app = create)]
async fn historical_slugs_stay_reserved_within_their_scope(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut first = create!(Historic {
        title: "Alpha",
        team_id: Some(1),
        ..
    })
    .await?;
    update!(first { title: "Beta" }).await?;
    assert_eq!(first.slug, "beta");
    assert_eq!(
        create!(Historic {
            title: "Alpha",
            team_id: Some(1),
            ..
        })
        .await?
        .slug,
        "alpha-2"
    );
    assert_eq!(
        create!(Historic {
            title: "Alpha",
            team_id: Some(2),
            ..
        })
        .await?
        .slug,
        "alpha"
    );

    // Moving to a team where the slug is taken regenerates it.
    let mut moved = create!(Historic {
        title: "Gamma",
        team_id: Some(3),
        ..
    })
    .await?;
    create!(Historic {
        title: "Gamma",
        team_id: Some(4),
        ..
    })
    .await?;
    update!(moved { team_id: Some(4) }).await?;
    assert_eq!(moved.slug, "gamma-2");
    Ok(())
}

#[laravel::test(app = create)]
async fn stale_regeneration_keeps_suffixed_slugs_and_fixes_stale_ones(app: Application) -> laravel::Result<()> {
    use sluggable_for_rust_laravel::RegenerationMode;
    use sluggable_for_rust_laravel::data::RegenerateSlugsData;

    let _ = &app;
    create!(German { title: "Stale", .. }).await?;
    let second = create!(German { title: "Stale", .. }).await?;
    assert_eq!(second.slug, "stale-2");
    let mut renamed = create!(German { title: "Fresh", .. }).await?;
    SluggableManager
        .without_generation(async { update!(renamed { title: "Renamed" }).await })
        .await?;

    let slugs = SluggableManager.model::<German>();
    let report = slugs
        .regenerate(&RegenerateSlugsData {
            mode: RegenerationMode::Stale,
            ..RegenerateSlugsData::default()
        })
        .await?;
    assert_eq!(report.changed, 1, "{report:?}");
    assert_eq!(German::find_or_fail(renamed.id).await?.slug, "renamed");
    assert_eq!(German::find_or_fail(second.id).await?.slug, "stale-2");

    let filtered = slugs
        .regenerate(&RegenerateSlugsData {
            mode: RegenerationMode::All,
            columns: vec!["other".to_owned()],
            ..RegenerateSlugsData::default()
        })
        .await?;
    assert_eq!(filtered.changed, 0);
    let all = slugs
        .regenerate(&RegenerateSlugsData {
            mode: RegenerationMode::All,
            force: true,
            with_history: true,
            without_events: true,
            ..RegenerateSlugsData::default()
        })
        .await?;
    assert_eq!(all.scanned, 3);
    Ok(())
}

#[laravel::test(app = create)]
async fn a_manual_slug_that_normalizes_to_nothing_is_generated(app: Application) -> laravel::Result<()> {
    let _ = &app;
    assert_eq!(
        create!(German {
            title: "From Title",
            slug: "!!!",
            ..
        })
        .await?
        .slug,
        "from-title"
    );
    let mut skipped = create!(Skipping { title: "Some", .. }).await?;
    update!(skipped { title: "", slug: "???" }).await?;
    assert_eq!(skipped.slug, "");
    Ok(())
}

#[laravel::test(app = create)]
async fn nullable_columns_map_sources_and_computed_prefixes(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let note = create!(Note {
        title: Some("Plain".to_owned()),
        rank: Some(3),
        label: Some(common::map([("en", "Label"), ("sk", "Štítok")])),
        ..
    })
    .await?;
    assert_eq!(note.slug.as_deref(), Some("ranked-stitok-plain-3"));
    let empty = create!(Note {
        title: None,
        rank: None,
        label: None,
        ..
    })
    .await?;
    assert_eq!(empty.slug, None);
    let found = SluggableManager
        .model::<Note>()
        .find_by_slug("ranked-stitok-plain-3", None, None)
        .await?;
    assert_eq!(found.map(|note| note.id), Some(note.id));
    Ok(())
}

fixture!(BadSuffix, |d| d.suffix_with(|_, _| "not ok!".to_owned()));

#[laravel::test(app = create)]
async fn generation_errors_surface(app: Application) -> laravel::Result<()> {
    use sluggable_for_rust_laravel::ModelSlugs;

    let _ = &app;
    let empty = SluggableManager
        .without_generation(async { create!(Failing { title: "", .. }).await })
        .await?;
    let error = SluggableManager
        .model::<Failing>()
        .generate(&empty, true, None, None)
        .await
        .unwrap_err();
    assert!(matches!(error, SluggableError::EmptySource { .. }), "{error}");

    create!(BadSuffix { title: "Clash", .. }).await?;
    let error = create!(BadSuffix { title: "Clash", .. }).await.unwrap_err();
    assert!(error.to_string().contains("not ok!"), "{error}");

    assert_eq!(format!("{:?}", ModelSlugs::<Failing>::default()), "ModelSlugs");
    Ok(())
}

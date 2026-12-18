//! Regeneration, duplicates, indexes, the commands, the job and the collision retry.

mod common;

use common::{Post, TeamPost, create};
use laravel::event;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use sluggable_for_rust_laravel::data::RegenerateSlugsData;
use sluggable_for_rust_laravel::{
    RegenerationMode, SlugCollisionRetried, SluggableError, SluggableManager, SlugsRegenerated, retrying,
};

async fn seed(titles: &[&str]) -> laravel::Result<Vec<Post>> {
    let mut posts = Vec::new();
    for title in titles {
        posts.push(
            SluggableManager
                .without_generation(async { create!(Post { title: *title, .. }).await })
                .await?,
        );
    }
    Ok(posts)
}

#[laravel::test(app = create)]
async fn regeneration_backfills_missing_slugs(app: Application) -> laravel::Result<()> {
    let _ = &app;
    seed(&["One", "Two", "One"]).await?;
    let events = event::fake().only::<SlugsRegenerated>();
    let slugs = SluggableManager.model::<Post>();

    let dry = slugs
        .regenerate(&RegenerateSlugsData {
            dry_run: true,
            ..RegenerateSlugsData::default()
        })
        .await?;
    assert_eq!((dry.scanned, dry.changed, dry.samples.len()), (3, 3, 3));
    events.assert_dispatched_times::<SlugsRegenerated>(0);

    let report = slugs.regenerate(&RegenerateSlugsData::default()).await?;
    assert_eq!((report.scanned, report.changed), (3, 3));
    let mut stored: Vec<String> = Post::query().get().await?.into_iter().map(|post| post.slug).collect();
    stored.sort();
    assert_eq!(stored, ["one", "one-2", "two"]);
    events.assert_dispatched_times::<SlugsRegenerated>(1);

    let again = slugs.regenerate(&RegenerateSlugsData::default()).await?;
    assert_eq!(again.changed, 0);
    let bad = slugs
        .regenerate(&RegenerateSlugsData {
            chunk: 0,
            ..RegenerateSlugsData::default()
        })
        .await;
    assert!(matches!(bad, Err(SluggableError::InvalidDefinition(_))));
    Ok(())
}

#[laravel::test(app = create)]
async fn one_model_regenerates_and_recomputes(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut post = create!(Post { title: "First", .. }).await?;
    update!(post { title: "Second" }).await?;
    let slugs = SluggableManager.model::<Post>();
    let changes = slugs.recompute(&mut post, None, None).await?;
    assert_eq!((changes.len(), post.slug.as_str()), (1, "second"));
    let mut stored = Post::find_or_fail(post.id).await?;
    assert_eq!(stored.slug, "first");
    slugs.regenerate_model(&mut stored, None, None).await?;
    assert_eq!(Post::find_or_fail(post.id).await?.slug, "second");
    Ok(())
}

#[laravel::test(app = create)]
async fn the_queue_runs_one_job_per_chunk(app: Application) -> laravel::Result<()> {
    let _ = &app;
    seed(&["A", "B", "C"]).await?;
    let jobs = SluggableManager
        .model::<Post>()
        .queue_regeneration(&RegenerateSlugsData {
            chunk: 2,
            ..RegenerateSlugsData::default()
        })
        .await?;
    assert_eq!(jobs, 2);
    assert_eq!(Post::query().filter(Post::slug.eq("")).count().await?, 0);
    Ok(())
}

#[laravel::test(app = create)]
async fn duplicates_and_over_length_slugs_are_found(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let posts = seed(&["Dup", "Dup", "Fine"]).await?;
    for (post, slug) in posts.into_iter().zip(["dup", "dup", "a-very-long-slug-beyond-twenty"]) {
        let mut post = TeamPost::find_or_fail(post.id).await?;
        SluggableManager
            .without_generation(async { update!(post { slug: slug }).await })
            .await?;
    }
    let findings = SluggableManager.model::<TeamPost>().duplicates(None, None).await?;
    assert_eq!(findings.len(), 2, "{findings:?}");
    assert!(findings.iter().any(|finding| finding.over_length));
    assert!(
        findings
            .iter()
            .any(|finding| finding.keys.len() == 2 && finding.slug == "dup")
    );
    Ok(())
}

#[laravel::test(app = create)]
async fn indexes_are_created_once(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let slugs = SluggableManager.model::<Post>();
    let dry = slugs.indexes(true, None).await?;
    assert_eq!(dry.created, ["posts_slug_slug_unique"]);
    let created = slugs.indexes(false, None).await?;
    assert_eq!(created.created.len(), 1);
    let again = slugs.indexes(false, None).await?;
    assert_eq!((again.created.len(), again.skipped.len()), (0, 1));
    Ok(())
}

#[laravel::test(app = create)]
async fn a_unique_violation_is_retried_with_a_fresh_slug(app: Application) -> laravel::Result<()> {
    let _ = &app;
    SluggableManager.model::<Post>().indexes(false, None).await?;
    create!(Post { title: "Race", .. }).await?;
    let events = event::fake().only::<SlugCollisionRetried>();
    let mut attempts = 0;
    // The first attempt writes the taken slug as a seed would (generation off), the retry
    // generates.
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
    events.assert_dispatched_times::<SlugCollisionRetried>(1);
    Ok(())
}

fn create_for_ddl() -> Application {
    common::create_for_ddl("sluggable_commands")
}

#[laravel::test(app = create_for_ddl)]
async fn the_commands_run_the_actions(app: Application) -> laravel::Result<()> {
    common::fresh(&app).await;
    seed(&["Cmd", "Cmd"]).await?;
    app.command("sluggable:duplicates post").await.assert_successful();
    app.command("sluggable:regenerate post --dry-run")
        .await
        .assert_successful()
        .assert_output_contains("cmd")
        .assert_error_output_contains("Would change 2 of 2 row(s).");
    app.command("sluggable:regenerate post")
        .await
        .assert_successful()
        .assert_error_output_contains("Changed 2 of 2 row(s).");
    app.command("sluggable:regenerate post --mode=all")
        .expects_confirmation(
            "--mode=all rewrites existing slugs (and therefore URLs). Continue?",
            false,
        )
        .await
        .assert_failed();
    app.command("sluggable:regenerate post --mode=all --force --queue")
        .await
        .assert_successful()
        .assert_error_output_contains("Dispatched 1 job(s).");
    app.command("sluggable:regenerate post --mode=sideways")
        .await
        .assert_failed();
    app.command("sluggable:regenerate nothing")
        .await
        .assert_failed()
        .assert_error_output_contains("not a registered sluggable model");
    app.command("sluggable:duplicates post")
        .await
        .assert_successful()
        .assert_error_output_contains("No duplicate");
    // MySQL has no partial or expression indexes: a plain unique index (PHP `MysqlSlugIndexes`).
    let ddl = if common::on_mysql() {
        "add unique index"
    } else {
        "create unique index"
    };
    app.command("sluggable:indexes post --dry-run")
        .await
        .assert_successful()
        .assert_output_contains(ddl);
    app.command("sluggable:indexes post")
        .await
        .assert_successful()
        .assert_error_output_contains("Created 1 index(es)");
    app.command("sluggable:prune-history")
        .await
        .assert_successful()
        .assert_error_output_contains("Pruned 0");
    let _ = RegenerationMode::All;
    Ok(())
}

#[laravel::test(app = create)]
async fn command_errors_and_findings_are_reported(app: Application) -> laravel::Result<()> {
    let posts = seed(&["Dup", "Dup"]).await?;
    for post in posts {
        let mut post = post;
        SluggableManager
            .without_generation(async { update!(post { slug: "dup" }).await })
            .await?;
    }
    app.command("sluggable:duplicates post")
        .await
        .assert_successful()
        .assert_output_contains("duplicate")
        .assert_error_output_contains("1 problem(s) found.");
    app.command("sluggable:duplicates post --locale=bad!")
        .await
        .assert_failed();
    // A locale filter only applies to locale-map slugs (as in PHP); a string slug ignores it.
    app.command("sluggable:regenerate post --locale=bad!")
        .await
        .assert_successful();
    app.command("sluggable:indexes post").await.assert_failed();
    app.command("sluggable:duplicates nothing").await.assert_failed();
    app.command("sluggable:indexes nothing").await.assert_failed();
    Ok(())
}

#[laravel::test(app = create)]
async fn the_history_factory_makes_entries(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let entry = sluggable_for_rust_laravel::SlugHistory::factory().create().await?;
    assert_ne!(entry.slug, "");
    Ok(())
}

#[laravel::test(app = create)]
async fn generating_from_an_empty_source(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let post = SluggableManager
        .without_generation(async { create!(Post { title: "", .. }).await })
        .await?;
    let slug = SluggableManager
        .model::<Post>()
        .generate(&post, true, None, None)
        .await?;
    assert_eq!(slug.len(), 8);
    Ok(())
}

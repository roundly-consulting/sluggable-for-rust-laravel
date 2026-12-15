//! Locale-map slugs: target policies, fallbacks, cross-locale uniqueness and history.

mod common;
#[path = "common/pages.rs"]
mod pages;

use common::Page;
use common::map;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use pages::*;
use sluggable_for_rust_laravel::{SlugHistory, SluggableManager};

fn create() -> Application {
    common::configure()
        .with_events(|events, _| {
            sluggable_for_rust_laravel::observe::<PerLocale>(events);
            sluggable_for_rust_laravel::observe::<Picked>(events);
        })
        .create()
}

#[laravel::test(app = create)]
async fn supported_locales_fall_back_to_the_fallback_source(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let page = create!(Supported {
        title: map([("en", "Tea")]),
        ..
    })
    .await?;
    assert_eq!(page.slug, Some(map([("en", "tea"), ("sk", "tea")])));
    let slugs = SluggableManager.model::<Supported>();
    assert_eq!(slugs.current_slug(&page, None).await?.as_deref(), Some("tea"));
    assert_eq!(slugs.slug_map(&page, None)?.len(), 2);
    Ok(())
}

#[laravel::test(app = create)]
async fn the_current_locale_only(app: Application) -> laravel::Result<()> {
    let _ = &app;
    package_toolkit_for_rust_laravel::locale::set("sk");
    let page = create!(CurrentOnly {
        title: map([("en", "Tea"), ("sk", "Čaj")]),
        ..
    })
    .await?;
    assert_eq!(page.slug, Some(map([("sk", "caj")])));
    let found = SluggableManager
        .model::<CurrentOnly>()
        .find_by_slug("caj", None, None)
        .await?;
    assert_eq!(found.map(|page| page.id), Some(page.id));
    let generated = SluggableManager
        .model::<CurrentOnly>()
        .generate(&page, true, None, Some("en"))
        .await?;
    assert_eq!(generated, "tea");
    Ok(())
}

#[laravel::test(app = create)]
async fn listed_locales_only(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let page = create!(Listed {
        title: map([("en", "Green"), ("sk", "Zelená")]),
        ..
    })
    .await?;
    assert_eq!(page.slug, Some(map([("sk", "zelena")])));
    Ok(())
}

#[laravel::test(app = create)]
async fn across_locales_one_slug_is_used_once(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut page = create!(Picked {
        title: map([("en", "Same"), ("sk", "Same")]),
        ..
    })
    .await?;
    let slug = page.slug.clone().unwrap().0;
    assert_ne!(slug["en"], slug["sk"], "{slug:?}");
    update!(page {
        title: map([("en", "Other"), ("sk", "Same")])
    })
    .await?;
    assert_eq!(page.slug.clone().unwrap().0["en"], "other");
    let indexes = SluggableManager.model::<Picked>().indexes(true, None).await?;
    assert_eq!(indexes.created, [] as [std::string::String; 0]);
    Ok(())
}

#[laravel::test(app = create)]
async fn per_locale_history_and_indexes(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut page = create!(PerLocale {
        title: map([("en", "First"), ("sk", "Prvý")]),
        ..
    })
    .await?;
    update!(page {
        title: map([("en", "Second"), ("sk", "Prvý")])
    })
    .await?;
    assert_eq!(page.slug, Some(map([("en", "second"), ("sk", "prvy")])));
    let entries = SlugHistory::query().get().await?;
    assert_eq!(entries.len(), 1);
    assert_eq!((entries[0].locale.as_str(), entries[0].slug.as_str()), ("en", "first"));
    let found = SluggableManager
        .model::<PerLocale>()
        .find_in_history("first", None, Some("en"))
        .await?;
    assert_eq!(found.map(|page| page.id), Some(page.id));

    let report = SluggableManager.model::<PerLocale>().indexes(false, None).await?;
    assert_eq!(
        report.created,
        ["pages_slug_en_slug_unique", "pages_slug_sk_slug_unique"]
    );
    let duplicates = SluggableManager
        .model::<PerLocale>()
        .duplicates(None, Some("en"))
        .await?;
    assert_eq!(duplicates, [] as [sluggable_for_rust_laravel::data::SlugDuplicate; 0]);
    let changes = SluggableManager
        .model::<PerLocale>()
        .recompute(&mut page, None, Some(vec!["sk".to_owned()]))
        .await?;
    assert_eq!(changes, [] as [sluggable_for_rust_laravel::data::SlugChange; 0]);
    Ok(())
}

#[laravel::test(app = create)]
async fn non_null_maps_regenerate_recompute_and_report(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut page = create!(MapPage {
        title: map([("en", "Map"), ("sk", "Mapa")]),
        ..
    })
    .await?;
    assert_eq!(page.slug, map([("en", "map"), ("sk", "mapa")]));
    update!(page {
        title: map([("en", "Atlas"), ("sk", "Mapa")])
    })
    .await?;
    assert_eq!(page.slug, map([("en", "atlas"), ("sk", "mapa")]));
    let twin = create!(MapPage {
        title: map([("en", "Atlas")]),
        ..
    })
    .await?;
    assert_eq!(twin.slug, map([("en", "atlas-2")]));

    let slugs = SluggableManager.model::<MapPage>();
    page.title = map([("en", "Globe"), ("sk", "Glóbus")]);
    let changes = slugs.recompute(&mut page, None, None).await?;
    assert_eq!(changes.len(), 2);
    assert_eq!(page.slug, map([("en", "globe"), ("sk", "globus")]));
    assert!(slugs.find_by_slug("atlas-2", None, Some("en")).await?.is_some());
    assert_eq!(
        slugs.duplicates(None, None).await?,
        [] as [sluggable_for_rust_laravel::data::SlugDuplicate; 0]
    );

    let mut nullable = create!(Page {
        title: map([("en", "Null")]),
        ..
    })
    .await?;
    let page_slugs = SluggableManager.model::<Page>();
    nullable.title = map([("en", "Void")]);
    page_slugs.recompute(&mut nullable, None, None).await?;
    assert_eq!(nullable.slug, Some(map([("en", "void")])));
    assert!(page_slugs.find_by_slug("null", None, None).await?.is_some());
    assert!(format!("{:?}", page_slugs.definition(None)?.format).contains("separator"));
    Ok(())
}

/// English and Slovak, and only those may hold a slug.
struct StrictLocales;

impl sluggable_for_rust_laravel::SlugLocales for StrictLocales {
    fn supported(&self) -> Vec<String> {
        vec!["en".to_owned(), "sk".to_owned()]
    }
    fn fallback(&self) -> Option<String> {
        None
    }
    fn current(&self) -> String {
        package_toolkit_for_rust_laravel::locale::current()
    }
    fn accepts(&self, locale: &str) -> bool {
        self.supported().iter().any(|supported| supported == locale)
    }
}

fn strict() -> Application {
    common::configure()
        .with_services(|app| {
            app.instance_as(
                std::sync::Arc::new(StrictLocales) as std::sync::Arc<dyn sluggable_for_rust_laravel::SlugLocales>
            );
        })
        .create()
}

#[laravel::test(app = strict)]
async fn a_locale_source_may_refuse_a_slug_locale(app: Application) -> laravel::Result<()> {
    let _ = &app;
    package_toolkit_for_rust_laravel::locale::set("de");
    let refused = create!(CurrentOnly {
        title: map([("de", "Tee")]),
        ..
    })
    .await;
    let error = refused.unwrap_err().to_string();
    assert_eq!(
        error,
        "The slug [slug.de] on [current_only] can't be written: the locale [de] is not supported."
    );
    package_toolkit_for_rust_laravel::locale::set("sk");
    let page = create!(CurrentOnly {
        title: map([("sk", "Čaj")]),
        ..
    })
    .await?;
    assert_eq!(page.slug, Some(map([("sk", "caj")])));
    Ok(())
}

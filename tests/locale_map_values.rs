//! Locale maps held by another crate's column type (the translatable twin's `Translations`), read
//! and written through the `LocaleMapValue` seam, PHP's `ProvidesLocaleMaps`.

mod common;

use std::collections::BTreeMap;

use common::create;
use laravel::db;
use laravel::model::{Changes, Draft, Hooks, create, model, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use sluggable_for_rust_laravel::{LocaleMap, LocaleMapValue, SlugDefinition, SlugOptions, Sluggable};

/// A locale map type of its own, like the translatable twin's.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, db::Json)]
#[serde(transparent)]
struct Titles(BTreeMap<String, String>);

impl LocaleMapValue for Titles {
    fn to_locale_map(&self) -> LocaleMap {
        self.0.clone()
    }

    fn from_locale_map(map: LocaleMap) -> Self {
        Self(map)
    }
}

fn titles<const N: usize>(pairs: [(&str, &str); N]) -> Titles {
    Titles(
        pairs
            .iter()
            .map(|(locale, value)| ((*locale).to_owned(), (*value).to_owned()))
            .collect(),
    )
}

#[model(table = "pages", morph = "titled_page", hooks)]
struct TitledPage {
    id: i64,
    title: Titles,
    slug: Option<Titles>,
    created_at: Option<Timestamp>,
    updated_at: Option<Timestamp>,
}

impl sluggable_for_rust_laravel::SoftDeletable for TitledPage {}

impl Sluggable for TitledPage {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(TitledPage::slug)
            .from(TitledPage::title)
            .route_key(true)])
    }
}

impl Hooks for TitledPage {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

#[laravel::test(app = create)]
async fn a_custom_map_type_gets_per_locale_slugs(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let title = titles([("en", "Hello World"), ("sk", "Ahoj Svet")]);
    let page = create!(TitledPage { title }).await?;
    assert_eq!(page.slug, Some(titles([("en", "hello-world"), ("sk", "ahoj-svet")])));

    let title = titles([("en", "Hello World"), ("sk", "Ahoj")]);
    let twin = create!(TitledPage { title }).await?;
    assert_eq!(twin.slug, Some(titles([("en", "hello-world-2"), ("sk", "ahoj")])));

    let found = TitledPage::find_by_slug("ahoj-svet").await?.map(|page| page.id);
    assert_eq!(found, Some(page.id));
    Ok(())
}

#[laravel::test(app = create)]
async fn a_custom_map_type_is_rewritten_on_update(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let title = titles([("en", "First")]);
    let mut page = create!(TitledPage { title }).await?;
    let slug = Some(titles([("en", "Second Try")]));
    update!(page { slug }).await?;
    assert_eq!(page.slug, Some(titles([("en", "second-try")])));
    Ok(())
}

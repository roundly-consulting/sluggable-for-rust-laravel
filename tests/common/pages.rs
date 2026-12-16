//! Locale-map fixtures on `pages`.

#![allow(missing_docs)] // Host-style fixtures.

use laravel::db::Json;
use laravel::model::{Changes, Draft, Hooks, model};
use laravel::time::Timestamp;
use sluggable_for_rust_laravel::{
    LocaleFallback, LocaleMap, SlugDefinition, SlugOptions, Sluggable, TargetLocales, UpdatePolicy,
};

macro_rules! page_fixture {
    ($name:ident, |$def:ident| $options:expr) => {
        #[model(table = "pages", hooks)]
        pub struct $name {
            pub id: i64,
            pub title: Json<LocaleMap>,
            pub slug: Option<Json<LocaleMap>>,
            pub created_at: Option<Timestamp>,
            pub updated_at: Option<Timestamp>,
        }

        impl sluggable_for_rust_laravel::SoftDeletable for $name {}

        impl Sluggable for $name {
            fn slug_options() -> SlugOptions<Self> {
                let $def = SlugDefinition::new($name::slug).from($name::title);
                SlugOptions::new([$options])
            }
        }

        impl Hooks for $name {
            async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
                sluggable_for_rust_laravel::creating(draft).await
            }

            async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
                sluggable_for_rust_laravel::updating(self, changes).await
            }
        }
    };
}

page_fixture!(Supported, |d| d
    .locales(TargetLocales::Supported)
    .fallback(LocaleFallback::Fallback));
page_fixture!(CurrentOnly, |d| d
    .locales(TargetLocales::Current)
    .fallback(LocaleFallback::None));
page_fixture!(Listed, |d| d
    .locales_list(["sk"])
    .source_locale("en")
    .fallback_locale(Some("sk")));
page_fixture!(Picked, |d| d
    .locales_using(|_| vec!["en".to_owned(), "sk".to_owned()])
    .unique_across_locales()
    .on_update(UpdatePolicy::WhenSourceChanges));
page_fixture!(PerLocale, |d| d
    .per_locale_uniqueness()
    .regenerate_on_update()
    .keep_history(true));

#[model(table = "pages", hooks)]
pub struct MapPage {
    pub id: i64,
    pub title: Json<LocaleMap>,
    pub slug: Json<LocaleMap>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl sluggable_for_rust_laravel::SoftDeletable for MapPage {}

impl Sluggable for MapPage {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(MapPage::slug)
            .from(MapPage::title)
            .regenerate_on_update()])
    }
}

impl Hooks for MapPage {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

//! A fixture model per option set, all on `posts` (morph name: the type name in snake case).

#![allow(missing_docs)] // Host-style fixtures.

use laravel::model::{Changes, Draft, Hooks, model};
use laravel::time::Timestamp;
use sluggable_for_rust_laravel::{
    EmptySourcePolicy, ManualSlugPolicy, SlugDefinition, SlugOptions, Sluggable, Source, UpdatePolicy,
};

#[macro_export]
macro_rules! fixture {
    ($name:ident, |$def:ident| $options:expr) => {
        #[model(table = "posts", hooks)]
        pub struct $name {
            pub id: i64,
            pub title: String,
            #[default]
            pub slug: String,
            pub team_id: Option<i64>,
            #[default]
            pub published: bool,
            pub created_at: Option<Timestamp>,
            pub updated_at: Option<Timestamp>,
            pub deleted_at: Option<Timestamp>,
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

fixture!(Affixed, |d| d
    .prefix("news")
    .suffix_using(|_, _| "2026".to_owned())
    .separator("_")
    .max_words(Some(2)));
fixture!(Strict, |d| d.manual(ManualSlugPolicy::Strict).max_length(12));
fixture!(Verbatim, |d| d
    .manual(ManualSlugPolicy::Verbatim)
    .on_update(UpdatePolicy::Never));
fixture!(Skipping, |d| d
    .when_empty_source(EmptySourcePolicy::Skip)
    .on_update(UpdatePolicy::WhenSourceChanges));
fixture!(Failing, |d| d.when_empty_source(EmptySourcePolicy::Fail));
fixture!(RandomEmpty, |d| d.random_length(6).lowercase(false));
fixture!(RandomSuffix, |d| d.random_suffix(Some(5)));
fixture!(CustomSuffix, |d| d.suffix_with(|_, attempt| format!("v{attempt}")));
fixture!(Sequential, |d| d.sequential_suffix(Some(10)).reserved(["admin"]));
fixture!(NotUnique, |d| d.not_unique().unicode(true).lowercase(false));
fixture!(Custom, |d| d
    .using(|text, _| format!("custom-{}", text.len()))
    .dictionary([("&", "and")]));
fixture!(German, |d| d.language(Some("de")).regenerate_on_update());
fixture!(Immutable, |d| d.immutable().on_create(true));
fixture!(Locked, |d| d.locked(true).regenerate_on_update());
fixture!(Skipped, |d| d
    .skip_when(|row| row.get(Skipped::published).copied().unwrap_or(false)));
fixture!(Trashed, |d| d
    .exclude_trashed(Trashed::deleted_at)
    .include_trashed(false));
fixture!(Scoped, |d| d.unique_where(|row| {
    laravel::db::col("team_id").eq(row.get(Scoped::team_id).copied().flatten().unwrap_or_default())
}));
fixture!(Computed, |_d| SlugDefinition::new(Computed::slug)
    .from(Source::computed(|row, _| {
        let title = row.get(Computed::title).cloned().unwrap_or_default();
        format!(
            "{title} {}",
            row.get(Computed::team_id).copied().flatten().unwrap_or_default()
        )
    }))
    .language_using(|_| Some("sk".to_owned())));
fixture!(TwoSources, |d| d
    .from(TwoSources::team_id)
    .retries(0)
    .avoid_historical_slugs(true)
    .keep_history(true));
fixture!(StrictTrashed, |d| d
    .manual(ManualSlugPolicy::Strict)
    .soft_deletes(StrictTrashed::deleted_at)
    .include_trashed(false));
fixture!(Historic, |d| d
    .unique_within(Historic::team_id)
    .keep_history(true)
    .avoid_historical_slugs(true)
    .on_update(UpdatePolicy::WhenSourceChanges));

#[model(table = "notes", hooks)]
pub struct Note {
    pub id: i64,
    pub title: Option<String>,
    pub rank: Option<i32>,
    pub label: Option<laravel::db::Json<sluggable_for_rust_laravel::LocaleMap>>,
    pub slug: Option<String>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl sluggable_for_rust_laravel::SoftDeletable for Note {}

impl Sluggable for Note {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(Note::slug)
            .from(Note::label)
            .from(Note::title)
            .from(Note::rank)
            .source_locale("sk")
            .prefix_using(|row, _| {
                if row.get(Note::rank).copied().flatten().is_some() {
                    "ranked".to_owned()
                } else {
                    String::new()
                }
            })
            .unique()
            .when_empty_source(EmptySourcePolicy::Skip)])
    }
}

impl Hooks for Note {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

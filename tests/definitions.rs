//! Definition validation (the PHP twin's messages), the format pipeline and the error texts.

mod common;

use common::{Page, Post};
use sluggable_for_rust_laravel::{
    EmptySourcePolicy, SlugDefinition, SlugFormat, SlugOptions, SluggableConfig, SluggableError, SuffixStrategy,
    Uniqueness, slugify,
};

fn error(options: &SlugOptions<Post>) -> String {
    match options.resolve(&SluggableConfig::defaults()) {
        Ok(_) => panic!("the definition resolved"),
        Err(error) => error.to_string(),
    }
}

fn post() -> SlugDefinition<Post> {
    SlugDefinition::new(Post::slug).from(Post::title)
}

#[test]
fn invalid_definitions_are_rejected_with_the_php_messages() {
    for (options, message) in [
        (SlugOptions::new([post().separator("/")]), "separator [/] is invalid"),
        (
            SlugOptions::new([post().unique_across_locales()]),
            "[uniqueAcrossLocales] applies to locale-map slugs only",
        ),
        (
            SlugOptions::new([post().locales_list(["en"])]),
            "[locales] applies to locale-map slugs only",
        ),
        (
            SlugOptions::new([SlugDefinition::new(Post::slug).from(Post::slug)]),
            "uses itself as its source",
        ),
        (SlugOptions::new([post().random_length(3)]), "randomLength"),
        (SlugOptions::new([post().retries(21)]), "retries"),
        (SlugOptions::new([post().sequential_suffix(Some(0))]), "suffixStart"),
        (SlugOptions::new([post().max_words(Some(0))]), "maxWords"),
        (SlugOptions::new([post().max_length(4)]), "maxLength 4"),
        (
            SlugOptions::new([post().prefix("a-long-prefix").max_length(10)]),
            "no room",
        ),
        (SlugOptions::new([post(), post()]), "more than once"),
        (
            SlugOptions::new([post().route_key(true)]).and(SlugDefinition::new(Post::title).route_key(true)),
            "more than one",
        ),
    ] {
        let found = error(&options);
        assert!(found.contains(message), "{found} lacks {message}");
    }
}

#[test]
fn chain_options_are_allowed_on_string_columns_as_in_php() {
    // PHP only rejects `uniqueAcrossLocales()` and `locales()` on a string column.
    let options = SlugOptions::new([post()
        .fallback(sluggable_for_rust_laravel::LocaleFallback::None)
        .per_locale_uniqueness()
        .fallback_locale(Some("en"))]);
    assert!(options.resolve(&SluggableConfig::defaults()).is_ok());
}

#[test]
fn defaults_resolve_from_the_config() {
    let definitions = SlugOptions::new([post()])
        .resolve(&SluggableConfig::defaults())
        .unwrap();
    let definition = &definitions[0];
    assert_eq!(definition.column_name(), "slug");
    assert!(!definition.is_localized() && definition.is_unique());
    assert_eq!(definition.uniqueness, Uniqueness::Global);
    assert_eq!(definition.suffix_strategy, SuffixStrategy::Sequential);
    assert_eq!(definition.empty_source, EmptySourcePolicy::Random);
    assert_eq!(definition.format.max_length, 255);
    assert_eq!(definition.language_for(Some("pt-BR")).as_deref(), Some("en"));
    assert_eq!(definition.scope_column_names(), [] as [&str; 0]);
    assert!(definition.suffix_pattern("hello").is_match("hello-12"));

    let page = SlugOptions::new([SlugDefinition::new(Page::slug).from(Page::title)])
        .resolve(&SluggableConfig::defaults())
        .unwrap();
    assert!(page[0].is_localized());
}

#[test]
fn custom_sluggers_must_return_url_safe_text() {
    let format = SlugFormat {
        slugger: Some(std::sync::Arc::new(|_: &str, _: Option<&str>| "not safe!".to_owned())),
        ..SlugFormat::default()
    };
    let failed = slugify("anything", &format, None, None).unwrap_err();
    assert!(matches!(failed, SluggableError::InvalidCustomOutput(_)), "{failed}");
}

#[test]
fn errors_read_like_the_php_ones() {
    let model = || "post".to_owned();
    let column = || "slug".to_owned();
    for (error, text) in [
        (SluggableError::InvalidLocale("x y".to_owned()), "x y"),
        (
            SluggableError::NoRoomForBody {
                fixed: 9,
                max_length: 9,
            },
            "take 9 of its 9",
        ),
        (SluggableError::InvalidSuffix("a b".to_owned()), "a b"),
        (
            SluggableError::Exhausted {
                model: model(),
                column: column(),
                locale: Some("en".to_owned()),
            },
            "post",
        ),
        (
            SluggableError::EmptySource {
                model: model(),
                column: column(),
                locale: None,
            },
            "empty",
        ),
        (
            SluggableError::UnsafeValue {
                model: model(),
                column: column(),
                locale: None,
            },
            "whitespace",
        ),
        (
            SluggableError::TooLong {
                model: model(),
                column: column(),
                locale: None,
                length: 300,
                max_length: 255,
            },
            "300",
        ),
        (
            SluggableError::AlreadyTaken {
                model: model(),
                column: column(),
                locale: None,
                value: "x".to_owned(),
            },
            "already taken",
        ),
        (
            SluggableError::RetriesExhausted {
                model: model(),
                column: column(),
            },
            "every retry",
        ),
        (
            SluggableError::Moved {
                model: model(),
                requested: "a".to_owned(),
                current: "b".to_owned(),
                status: 301,
            },
            "moved",
        ),
        (
            SluggableError::NotFound {
                model: model(),
                slug: "a".to_owned(),
            },
            "No query results",
        ),
        (SluggableError::UnsupportedDriver("sqlsrv".to_owned()), "sqlsrv"),
        (
            SluggableError::UnsupportedKey("thing".to_owned()),
            "sluggable.key_type [bigint]",
        ),
    ] {
        assert!(error.to_string().contains(text), "{error} lacks {text}");
    }
}

#[test]
fn index_plans_reject_bad_identifiers_and_cover_mysql_generated_columns() {
    use sluggable_for_rust_laravel::{Engine, SlugIndexSpec, SlugStorage, plan};

    let spec = |storage, include_trashed, locales: &[&str]| SlugIndexSpec {
        table: "posts".to_owned(),
        column: "slug".to_owned(),
        storage,
        scope: Vec::new(),
        include_trashed,
        locales: locales.iter().map(|locale| (*locale).to_owned()).collect(),
        deleted_at: "deleted_at".to_owned(),
        max_length: 1000,
        connection: None,
    };
    let live = plan(&spec(SlugStorage::String, false, &[]), Engine::Mysql).unwrap();
    assert_eq!(live[0].generated_column.as_deref(), Some("slug__live"));
    assert!(
        live[0].statements[0]
            .contains("varchar(768) as (if(`deleted_at` is null, `slug`, null)) virtual null invisible")
    );
    let maps = plan(&spec(SlugStorage::LocaleMap, false, &["en", "pt-BR"]), Engine::Mysql).unwrap();
    assert_eq!(maps.len(), 2);
    assert!(
        maps[1].statements[0].contains("json_extract(`slug`, '$.\"pt-BR\"')"),
        "{}",
        maps[1].statements[0]
    );

    let mut bad = spec(SlugStorage::String, true, &[]);
    bad.table = "posts; drop".to_owned();
    assert!(
        plan(&bad, Engine::Sqlite)
            .unwrap_err()
            .to_string()
            .contains("not a valid SQL identifier")
    );
    let clash = plan(&spec(SlugStorage::LocaleMap, true, &["pt-BR", "pt_BR"]), Engine::Sqlite).unwrap_err();
    assert!(
        clash.to_string().contains("normalise to the same index name"),
        "{clash}"
    );
    assert!(plan(&spec(SlugStorage::LocaleMap, true, &["not a locale"]), Engine::Sqlite).is_err());
    assert!(matches!(
        Engine::from_driver("sqlsrv"),
        Err(SluggableError::UnsupportedDriver(_))
    ));
    assert_eq!(Engine::from_driver("mariadb").unwrap(), Engine::Mysql);
}

#[test]
fn locale_identifiers() {
    use sluggable_for_rust_laravel::is_locale;

    assert!(is_locale("en") && is_locale("pt-BR") && is_locale("zh_Hant_TW"));
    assert!(!is_locale("") && !is_locale("en us") && !is_locale(&"a".repeat(36)));
}

#[test]
fn enums_read_their_php_values() {
    use sluggable_for_rust_laravel::{RedirectStatus, RegenerationMode};

    assert_eq!("stale".parse::<RegenerationMode>().unwrap(), RegenerationMode::Stale);
    assert!("sideways".parse::<RegenerationMode>().is_err());
    assert_eq!(RegenerationMode::All.to_string(), "all");
    assert_eq!("308".parse::<RedirectStatus>().unwrap().code(), 308);
    assert_eq!(serde_json::to_string(&RedirectStatus::Found).unwrap(), "\"302\"");
}

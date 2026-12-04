//! Byte-for-byte parity with the PHP twin: every case in the goldens was produced by
//! `sluggable-for-laravel` (`tests/Fixtures/contract/`, copied by `./parity.sh`).

use serde_json::Value;
use sluggable_for_rust_laravel::{
    Engine, SlugFormat, SlugIndexSpec, SlugStorage, compose, index_name, is_normalized, is_safe_segment, live_column,
    locale_column, plan, slugify, to_ascii, truncate,
};
use testing_for_rust_laravel::goldens;

const DIR: &str = env!("CARGO_MANIFEST_DIR");

fn text(case: &Value, key: &str) -> String {
    case[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} in {case}"))
        .to_owned()
}

fn size(case: &Value, key: &str) -> usize {
    usize::try_from(case[key].as_u64().unwrap_or_else(|| panic!("{key} in {case}"))).unwrap()
}

fn flag(case: &Value, key: &str) -> bool {
    case[key].as_bool().unwrap_or_else(|| panic!("{key} in {case}"))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_transliteration_table_is_the_php_one() {
    goldens::assert_bytes_match(
        DIR,
        "contract/transliteration.json",
        include_bytes!("../resources/transliteration.json"),
    );
}

#[test]
fn slugify_matches_php_for_every_case() {
    let cases = goldens::json(DIR, "contract/slugify.json");
    let cases = cases.as_array().unwrap();
    assert!(cases.len() > 2500, "the corpus shrank to {}", cases.len());
    let mut failures = Vec::new();
    for case in cases {
        let format = SlugFormat {
            separator: text(case, "separator"),
            max_length: size(case, "max_length"),
            max_words: case["max_words"].as_u64().map(|words| usize::try_from(words).unwrap()),
            dictionary: case["dictionary"]
                .as_array()
                .unwrap()
                .iter()
                .map(|pair| {
                    (
                        pair[0].as_str().unwrap().to_owned(),
                        pair[1].as_str().unwrap().to_owned(),
                    )
                })
                .collect(),
            lowercase: flag(case, "lowercase"),
            unicode: flag(case, "unicode"),
            max_source_length: size(case, "max_source_length"),
            ..SlugFormat::default()
        };
        let language = text(case, "language");
        let actual = slugify(&text(case, "input"), &format, Some(&language), None).unwrap();
        if actual != text(case, "expected") {
            failures.push(format!("{case} => {actual:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} differ:\n{}",
        failures.len(),
        cases.len(),
        failures[..failures.len().min(20)].join("\n")
    );
}

#[test]
fn ascii_matches_php_for_every_case() {
    let golden = goldens::json(DIR, "contract/slugger.json");
    let mut failures = Vec::new();
    for case in golden["ascii"].as_array().unwrap() {
        let actual = to_ascii(&text(case, "input"), &text(case, "language"));
        if actual != text(case, "expected") {
            failures.push(format!("{case} => {actual:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures[..failures.len().min(20)].join("\n"));
}

#[test]
fn compose_matches_php() {
    let golden = goldens::json(DIR, "contract/slugger.json");
    for case in golden["compose"].as_array().unwrap() {
        let format = SlugFormat {
            separator: text(case, "separator"),
            max_length: size(case, "max_length"),
            ..SlugFormat::default()
        };
        let actual = compose(
            &text(case, "body"),
            &format,
            &text(case, "prefix"),
            &text(case, "suffix"),
            case["collision"].as_str(),
        );
        match case["expected"].as_str() {
            Some(expected) => assert_eq!(actual.unwrap(), expected, "{case}"),
            None => assert_eq!(actual.unwrap_err().to_string(), text(case, "error"), "{case}"),
        }
    }
}

#[test]
fn truncate_matches_php() {
    let golden = goldens::json(DIR, "contract/slugger.json");
    for case in golden["truncate"].as_array().unwrap() {
        assert_eq!(
            truncate(&text(case, "value"), size(case, "limit"), &text(case, "separator")),
            text(case, "expected"),
            "{case}"
        );
    }
}

#[test]
fn safe_segments_match_php() {
    let golden = goldens::json(DIR, "contract/slugger.json");
    for case in golden["safe_segment"].as_array().unwrap() {
        assert_eq!(is_safe_segment(&text(case, "value")), flag(case, "expected"), "{case}");
    }
}

#[test]
fn normalized_checks_match_php() {
    let golden = goldens::json(DIR, "contract/slugger.json");
    for case in golden["normalized"].as_array().unwrap() {
        let format = SlugFormat {
            separator: text(case, "separator"),
            max_length: size(case, "max_length"),
            dictionary: Vec::new(),
            lowercase: flag(case, "lowercase"),
            unicode: flag(case, "unicode"),
            ..SlugFormat::default()
        };
        assert_eq!(
            is_normalized(&text(case, "value"), &format, Some("en")),
            flag(case, "expected"),
            "{case}"
        );
    }
}

#[test]
fn index_names_match_php() {
    let golden = goldens::json(DIR, "contract/slugger.json");
    for case in golden["index_names"].as_array().unwrap() {
        let (table, column, locale) = (text(case, "table"), text(case, "column"), case["locale"].as_str());
        assert_eq!(index_name(&table, &column, locale), text(case, "index"), "{case}");
        assert_eq!(live_column(&column), text(case, "live_column"), "{case}");
        if let Some(locale) = locale {
            assert_eq!(locale_column(&column, locale), text(case, "locale_column"), "{case}");
        }
    }
}

#[test]
fn index_ddl_matches_php() {
    let golden = goldens::json(DIR, "contract/indexes.json");
    let cases = golden.as_array().unwrap();
    assert!(cases.len() >= 10);
    for case in cases {
        let spec = SlugIndexSpec {
            table: text(case, "table"),
            column: text(case, "column"),
            storage: if text(case, "storage") == "locale_map" {
                SlugStorage::LocaleMap
            } else {
                SlugStorage::String
            },
            scope: strings(&case["scope"]),
            include_trashed: flag(case, "include_trashed"),
            locales: strings(&case["locales"]),
            deleted_at: "deleted_at".to_owned(),
            max_length: 255,
            connection: None,
        };
        let planned = plan(&spec, Engine::from_driver(&text(case, "driver")).unwrap()).unwrap();
        let actual: Vec<Value> = planned
            .iter()
            .map(|index| serde_json::json!({"name": index.name, "statements": index.statements}))
            .collect();
        assert_eq!(Value::Array(actual), case["indexes"], "{case}");
    }
}

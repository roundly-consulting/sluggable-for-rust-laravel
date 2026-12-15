use std::collections::BTreeMap;

use laravel::model::Model;
use package_toolkit_for_rust_laravel::database::query;

use crate::SluggableError;
use crate::data::SlugDuplicate;
use crate::definition::ResolvedDefinition;
use crate::generator::compares_loosely;
use crate::locales::locale_identifier;
use crate::row::SlugRow;

/// Scope values, locale and comparable slug: rows sharing one share a unique index entry.
type GroupKey = (Vec<(String, String)>, Option<String>, String);

/// Lists the slugs a unique index would reject: the PHP twin's `FindDuplicateSlugsAction`.
#[derive(Debug, Clone, Copy, Default)]
pub struct FindDuplicateSlugs;

impl FindDuplicateSlugs {
    /// The action.
    pub const fn new() -> Self {
        Self
    }

    /// Scans every row of `M` (1000 at a time) for the definitions (or `column` only).
    ///
    /// # Errors
    ///
    /// [`SluggableError::InvalidLocale`] for an invalid locale, or a failing query.
    pub async fn execute<M: Model>(
        &self,
        definitions: &[ResolvedDefinition<M>],
        column: Option<&str>,
        locale: Option<&str>,
    ) -> Result<Vec<SlugDuplicate>, SluggableError> {
        let locale = locale.map(locale_identifier).transpose()?;
        let mut findings = Vec::new();
        for definition in definitions {
            if column.is_some_and(|column| column != definition.column_name()) {
                continue;
            }
            let loosely = !definition.is_localized() && compares_loosely::<M>();
            let mut groups: BTreeMap<GroupKey, SlugDuplicate> = BTreeMap::new();
            let rows_query = match (definition.include_trashed, definition.trashed) {
                (false, Some(trashed)) => query::<M>().filter(trashed.is_null()),
                _ => query::<M>(),
            };
            let mut after = None;
            loop {
                let rows = crate::support::next_page(&rows_query, &mut after, 1000).await?;
                if rows.is_empty() {
                    break;
                }
                for row in rows {
                    let key = M::META.key.get(&row).to_string();
                    let scope: Vec<(String, serde_json::Value)> = definition
                        .scope_columns
                        .iter()
                        .map(|part| (part.name().to_owned(), part.describe(&row)))
                        .collect();
                    let values: Vec<(Option<String>, String)> = if definition.is_localized() {
                        definition
                            .column
                            .map(&SlugRow::Model(&row))
                            .into_iter()
                            .map(|(locale, slug)| (Some(locale), slug))
                            .collect()
                    } else {
                        definition
                            .column
                            .text(&SlugRow::Model(&row))
                            .map(|slug| (None, slug))
                            .into_iter()
                            .collect()
                    };
                    for (slug_locale, slug) in values {
                        if locale.is_some() && slug_locale != locale {
                            continue;
                        }
                        if slug.chars().count() > definition.format.max_length {
                            findings.push(SlugDuplicate {
                                column: definition.column_name().to_owned(),
                                locale: slug_locale.clone(),
                                slug: slug.clone(),
                                scope: scope.clone(),
                                keys: vec![key.clone()],
                                over_length: true,
                            });
                        }
                        if !definition.is_unique() {
                            continue;
                        }
                        let comparable = if loosely {
                            crate::ascii::to_ascii(&slug, "en").to_lowercase()
                        } else {
                            slug.clone()
                        };
                        groups
                            .entry((scope_key(&scope), slug_locale.clone(), comparable))
                            .or_insert_with(|| SlugDuplicate {
                                column: definition.column_name().to_owned(),
                                locale: slug_locale.clone(),
                                slug: slug.clone(),
                                scope: scope.clone(),
                                keys: Vec::new(),
                                over_length: false,
                            })
                            .keys
                            .push(key.clone());
                    }
                }
            }
            findings.extend(groups.into_values().filter(|group| group.keys.len() > 1));
        }
        Ok(findings)
    }
}

/// The scope as a group key: each value's JSON text (a `Value` has no order).
fn scope_key(scope: &[(String, serde_json::Value)]) -> Vec<(String, String)> {
    scope
        .iter()
        .map(|(column, value)| (column.clone(), value.to_string()))
        .collect()
}

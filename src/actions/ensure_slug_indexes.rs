use laravel::model::Model;

use crate::SluggableError;
use crate::definition::ResolvedDefinition;
use crate::enums::LocaleUniqueness;
use crate::indexes::{self, SlugIndexReport, SlugIndexSpec, SlugStorage};
use crate::locales::SlugLocales;

/// Creates the unique indexes a model's slug definitions need: the PHP twin's
/// `SlugIndexes::forModel()`.
#[derive(Debug, Clone, Copy, Default)]
pub struct EnsureSlugIndexes;

impl EnsureSlugIndexes {
    /// The action.
    pub const fn new() -> Self {
        Self
    }

    /// The index specs of the definitions (or `columns` only). Definitions without uniqueness, with
    /// a scope closure, or unique across locales get none (no index can express them).
    pub fn specs<M: Model>(
        &self,
        definitions: &[ResolvedDefinition<M>],
        columns: Option<&[String]>,
        locales: &dyn SlugLocales,
    ) -> Vec<SlugIndexSpec> {
        definitions
            .iter()
            .filter(|definition| {
                columns.is_none_or(|columns| columns.iter().any(|column| column == definition.column_name()))
            })
            .filter(|definition| {
                definition.is_unique()
                    && definition.scope.is_none()
                    && !(definition.is_localized() && definition.locale_uniqueness == LocaleUniqueness::AcrossLocales)
            })
            .map(|definition| SlugIndexSpec {
                table: M::META.table.to_owned(),
                column: definition.column_name().to_owned(),
                storage: if definition.is_localized() {
                    SlugStorage::LocaleMap
                } else {
                    SlugStorage::String
                },
                scope: definition.scope_column_names().into_iter().map(str::to_owned).collect(),
                include_trashed: definition.include_trashed,
                locales: if definition.is_localized() {
                    locales.supported()
                } else {
                    Vec::new()
                },
                deleted_at: definition
                    .trashed
                    .map_or_else(|| "deleted_at".to_owned(), |column| column.name().to_owned()),
                max_length: definition.format.max_length,
                connection: M::META.connection.map(str::to_owned),
            })
            .collect()
    }

    /// Creates (or, with `dry_run`, lists) the missing indexes.
    ///
    /// # Errors
    ///
    /// [`SluggableError::UnsupportedDriver`] on an engine without slug index DDL, an invalid
    /// identifier or locale, or a failing statement.
    pub async fn execute<M: Model>(
        &self,
        definitions: &[ResolvedDefinition<M>],
        columns: Option<&[String]>,
        locales: &dyn SlugLocales,
        dry_run: bool,
    ) -> Result<SlugIndexReport, SluggableError> {
        let mut report = SlugIndexReport::default();
        for spec in self.specs(definitions, columns, locales) {
            report.merge(indexes::ensure(&spec, dry_run).await?);
        }
        Ok(report)
    }
}

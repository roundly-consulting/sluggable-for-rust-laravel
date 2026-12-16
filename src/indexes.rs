//! The engine-native unique indexes a slug definition needs: the PHP twin's `SlugIndexes`,
//! `IndexNames` and drivers, with the same names and DDL (pinned by `tests/goldens/contract/indexes.json`).

use std::collections::HashMap;

use laravel::db::AssertSqlSafe;
use laravel::db::Driver;
use serde::Serialize;

use crate::SluggableError;
use crate::locales::{is_identifier, locale_identifier};

const MAX: usize = 60;

/// The name of a slug's unique index: `{table}_{column}[_{locale}]_slug_unique`, lowercased and
/// shortened with a crc32 past 60 bytes.
pub fn index_name(table: &str, column: &str, locale: Option<&str>) -> String {
    let suffix = locale.map_or_else(String::new, |locale| format!("_{}", normalize_locale(locale)));
    shorten(&format!("{table}_{column}{suffix}_slug_unique").to_lowercase())
}

/// The MySQL generated column of one locale: `{column}__{locale}`.
pub fn locale_column(column: &str, locale: &str) -> String {
    shorten(&format!("{column}__{}", normalize_locale(locale)))
}

/// The MySQL generated column holding live (not soft-deleted) slugs: `{column}__live`.
pub fn live_column(column: &str) -> String {
    shorten(&format!("{column}__live"))
}

fn normalize_locale(locale: &str) -> String {
    locale.replace('-', "_").to_lowercase()
}

fn shorten(name: &str) -> String {
    if name.len() <= MAX {
        return name.to_owned();
    }
    let checksum = crc32(name.as_bytes());
    let head: String = String::from_utf8_lossy(&name.as_bytes()[..51]).into_owned();
    format!("{head}_{checksum:08x}")
}

/// PHP's `crc32()` (CRC-32/ISO-HDLC, the zlib checksum), bit by bit: index names are short, and
/// Laravel Rust 0.3's tree ships no CRC crate.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0_u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// How a slug is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SlugStorage {
    /// A string column.
    String,
    /// A JSON locale map.
    LocaleMap,
}

/// What an index covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlugIndexSpec {
    /// The table.
    pub table: String,
    /// The slug column.
    pub column: String,
    /// String or locale map.
    pub storage: SlugStorage,
    /// Scope columns, in order.
    pub scope: Vec<String>,
    /// Whether soft-deleted rows keep their slugs taken.
    pub include_trashed: bool,
    /// The locales of a locale map.
    pub locales: Vec<String>,
    /// The soft-delete column.
    pub deleted_at: String,
    /// The slug's `max_length` (MySQL generated column length).
    pub max_length: usize,
    /// The model's connection (`None`: the default one).
    pub connection: Option<String>,
}

/// One planned index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedIndex {
    /// The index name.
    pub name: String,
    /// The statements creating it.
    pub statements: Vec<String>,
    /// The MySQL generated column it needs, if any.
    pub generated_column: Option<String>,
}

/// The database engines with slug index DDL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    /// SQLite.
    Sqlite,
    /// PostgreSQL.
    Postgres,
    /// MySQL / MariaDB.
    Mysql,
}

impl Engine {
    /// The engine of a driver name (`sqlite`, `pgsql`/`postgres`, `mysql`/`mariadb`).
    ///
    /// # Errors
    ///
    /// [`SluggableError::UnsupportedDriver`] for any other driver.
    pub fn from_driver(driver: &str) -> Result<Self, SluggableError> {
        match driver {
            "sqlite" => Ok(Self::Sqlite),
            "pgsql" | "postgres" | "postgresql" => Ok(Self::Postgres),
            "mysql" | "mariadb" => Ok(Self::Mysql),
            other => Err(SluggableError::UnsupportedDriver(other.to_owned())),
        }
    }

    /// The engine of a framework driver.
    pub const fn of(driver: Driver) -> Self {
        match driver {
            Driver::Sqlite => Self::Sqlite,
            Driver::Postgres => Self::Postgres,
            Driver::MySql | Driver::MariaDb => Self::Mysql,
        }
    }

    fn wrap(self, identifier: &str) -> String {
        match self {
            Self::Mysql => format!("`{}`", identifier.replace('`', "``")),
            Self::Sqlite | Self::Postgres => format!("\"{}\"", identifier.replace('"', "\"\"")),
        }
    }

    fn json_path(self, column: &str, locale: &str) -> String {
        match self {
            Self::Sqlite => format!("json_extract({}, '$.\"{locale}\"')", self.wrap(column)),
            Self::Postgres => format!("({}->>'{locale}')", self.wrap(column)),
            Self::Mysql => format!("json_unquote(json_extract({}, '$.\"{locale}\"'))", self.wrap(column)),
        }
    }
}

/// The indexes `spec` needs on `engine`, with their DDL.
///
/// # Errors
///
/// [`SluggableError::InvalidDefinition`] for a table, column or scope that isn't a plain
/// identifier, an invalid locale or two locales that share an index name.
pub fn plan(spec: &SlugIndexSpec, engine: Engine) -> Result<Vec<PlannedIndex>, SluggableError> {
    for identifier in [&spec.table, &spec.column, &spec.deleted_at]
        .into_iter()
        .chain(&spec.scope)
    {
        if !is_identifier(identifier) {
            return Err(SluggableError::invalid(format!(
                "The identifier [{}] is not a valid SQL identifier.",
                identifier.chars().take(64).collect::<String>()
            )));
        }
    }
    let locales = spec
        .locales
        .iter()
        .map(|locale| locale_identifier(locale))
        .collect::<Result<Vec<_>, _>>()?;
    let mut seen: HashMap<String, &str> = HashMap::new();
    for locale in &locales {
        let normalized = normalize_locale(locale);
        if let Some(first) = seen.get(&normalized)
            && *first != locale
        {
            return Err(SluggableError::invalid(format!(
                "The locales [{first}] and [{locale}] normalise to the same index name."
            )));
        }
        seen.insert(normalized, locale);
    }

    let table = engine.wrap(&spec.table);
    let scope: Vec<String> = spec.scope.iter().map(|column| engine.wrap(column)).collect();
    let with_scope = |last: String| [scope.clone(), vec![last]].concat().join(", ");

    if engine == Engine::Mysql {
        return Ok(mysql(spec, &table, &with_scope, &locales));
    }

    let filter = if spec.include_trashed {
        String::new()
    } else {
        format!(" where {} is null", engine.wrap(&spec.deleted_at))
    };
    let statement = |name: &str, last: String| {
        format!(
            "create unique index if not exists {} on {table} ({}){filter}",
            engine.wrap(name),
            with_scope(last)
        )
    };

    Ok(match spec.storage {
        SlugStorage::String => {
            let name = index_name(&spec.table, &spec.column, None);
            vec![PlannedIndex {
                statements: vec![statement(&name, engine.wrap(&spec.column))],
                name,
                generated_column: None,
            }]
        }
        SlugStorage::LocaleMap => locales
            .iter()
            .map(|locale| {
                let name = index_name(&spec.table, &spec.column, Some(locale));
                PlannedIndex {
                    statements: vec![statement(&name, engine.json_path(&spec.column, locale))],
                    name,
                    generated_column: None,
                }
            })
            .collect(),
    })
}

fn mysql(
    spec: &SlugIndexSpec,
    table: &str,
    with_scope: &dyn Fn(String) -> String,
    locales: &[String],
) -> Vec<PlannedIndex> {
    let engine = Engine::Mysql;
    let slug = engine.wrap(&spec.column);
    let deleted_at = engine.wrap(&spec.deleted_at);
    let add_index = |name: &str, column: String| {
        format!(
            "alter table {table} add unique index {} ({})",
            engine.wrap(name),
            with_scope(column)
        )
    };

    if spec.storage == SlugStorage::String {
        let name = index_name(&spec.table, &spec.column, None);
        if spec.include_trashed {
            return vec![PlannedIndex {
                statements: vec![add_index(&name, slug)],
                name,
                generated_column: None,
            }];
        }
        let live = live_column(&spec.column);
        return vec![PlannedIndex {
            statements: vec![
                format!(
                    "alter table {table} add column {} varchar({}) as (if({deleted_at} is null, {slug}, null)) virtual null invisible",
                    engine.wrap(&live),
                    spec.max_length.min(768)
                ),
                add_index(&name, engine.wrap(&live)),
            ],
            name,
            generated_column: Some(live),
        }];
    }

    let length = spec.max_length.min(768);
    locales
        .iter()
        .map(|locale| {
            let name = index_name(&spec.table, &spec.column, Some(locale));
            let generated = locale_column(&spec.column, locale);
            let path = format!("'$.\"{locale}\"'");
            let trashed = if spec.include_trashed { String::new() } else { format!("{deleted_at} is null and ") };
            PlannedIndex {
                statements: vec![
                    format!(
                        "alter table {table} add column {} varchar({length}) collate utf8mb4_bin as (case when {trashed}json_type(json_extract({slug}, {path})) = 'STRING' then json_unquote(json_extract({slug}, {path})) end) virtual null invisible",
                        engine.wrap(&generated)
                    ),
                    add_index(&name, engine.wrap(&generated)),
                ],
                name,
                generated_column: Some(generated),
            }
        })
        .collect()
}

/// What creating the indexes did ([`crate::actions::EnsureSlugIndexes`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SlugIndexReport {
    /// Indexes created (or, in a dry run, to create).
    pub created: Vec<String>,
    /// Indexes that already existed.
    pub skipped: Vec<String>,
    /// The statements run (or, in a dry run, to run).
    pub statements: Vec<String>,
}

impl SlugIndexReport {
    pub(crate) fn merge(&mut self, other: Self) {
        self.created.extend(other.created);
        self.skipped.extend(other.skipped);
        self.statements.extend(other.statements);
    }
}

/// Creates the indexes `spec` needs on its connection, skipping existing ones.
///
/// # Errors
///
/// [`SluggableError::UnsupportedDriver`] on an engine without slug index DDL, an invalid spec
/// (see [`plan`]), a missing soft-delete column, or a failing statement.
pub async fn ensure(spec: &SlugIndexSpec, dry_run: bool) -> Result<SlugIndexReport, SluggableError> {
    let connection = match &spec.connection {
        Some(name) => laravel::db::connection(name),
        None => laravel::db::default_connection(),
    }?;
    let engine = Engine::of(connection.driver());
    if !spec.include_trashed && !connection.schema().has_column(&spec.table, &spec.deleted_at).await? {
        return Err(SluggableError::invalid(format!(
            "The deleted-at column [{}.{}] is not a valid SQL identifier.",
            spec.table, spec.deleted_at
        )));
    }
    let mut report = SlugIndexReport::default();
    for index in plan(spec, engine)? {
        if connection
            .schema()
            .has_index(spec.table.as_str(), index.name.as_str())
            .await?
        {
            report.skipped.push(index.name);
            continue;
        }
        let statements = match &index.generated_column {
            Some(column) if connection.schema().has_column(&spec.table, column).await? => {
                index.statements[1..].to_vec()
            }
            _ => index.statements.clone(),
        };
        if !dry_run {
            for statement in &statements {
                connection.query(AssertSqlSafe(statement.clone())).unprepared().await?;
            }
        }
        report.created.push(index.name);
        report.statements.extend(statements);
    }
    Ok(report)
}

#[cfg(test)]
mod crc_tests {
    use super::crc32;

    #[test]
    fn crc32_is_phps() {
        // The CRC-32 check value, and PHP's `hash('crc32b', 'The quick brown fox jumps over the lazy dog')`.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b"The quick brown fox jumps over the lazy dog"), 0x414F_A339);
        assert_eq!(crc32(b""), 0);
    }
}

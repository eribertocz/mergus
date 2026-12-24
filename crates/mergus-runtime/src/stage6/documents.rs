//! The catalog documents of a run's publication (MG-REQ-0719.2): the `catalog_schema` of the
//! committed gold tables, kept when its structure did not change, and the `catalog_state`
//! with the integrity checks that ran.

use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter::VersionRef;
use mergus_catalog::{
    AggregateBuild, CatalogStore, CheckState, DocumentId, DocumentKind, EngineVersion,
    Partitioning, SchemaColumn, SchemaRelation, add_aggregate_builds, add_checks, aggregate_build,
    catalog_schema, catalog_state, document_id,
};
use mergus_contracts::canonical_json;
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table};
use mergus_contracts::names::catalog::{COLUMNS, NAME, NULLABLE, RELATIONS, SOURCE};
use mergus_ports::{DatabaseConnection, SqlValue, quote_identifier};
use serde_json::Value;

use super::place::Place;
use crate::{CheckResult, CheckStatus};

/// The engine of the gold's origin (MG-REQ-0211.1).
const ORIGIN_ENGINE: &str = "ducklake";

/// The engine that stores the gold relations.
const ENGINE: &str = "duckdb";

/// A `catalog_schema` built for one publication.
pub(super) struct Schema {
    /// Its identifier.
    pub(super) id: DocumentId,
    /// Its bytes; `None` when it is the previous one, already stored.
    pub(super) bytes: Option<Vec<u8>>,
    /// The document.
    pub(super) document: Value,
}

/// Builds the `catalog_schema` `snapshot` of the `described` relations, stored by the DuckDB
/// of `connection`. The previous schema, `previous`, is kept when the relations and the engine
/// did not change.
///
/// # Errors
///
/// Fails, with a message, when the version of DuckDB cannot be read or `snapshot` is empty.
pub(super) fn schema(
    connection: &mut dyn DatabaseConnection,
    environment: &str,
    snapshot: &str,
    described: &[SchemaRelation],
    previous: Option<(DocumentId, Value)>,
) -> Result<Schema, String> {
    let engine = EngineVersion {
        name: ENGINE.to_owned(),
        version: engine_version(connection)?,
    };
    let id =
        document_id(ORIGIN_ENGINE, environment, snapshot).map_err(|error| error.to_string())?;
    let document = catalog_schema(&id, &engine, described).document;
    if let Some((previous_id, previous)) = previous
        && same_structure(&previous, &document)
    {
        return Ok(Schema {
            id: previous_id,
            bytes: None,
            document: previous,
        });
    }
    let bytes = Some(canonical_json(&document).into_bytes());
    Ok(Schema {
        id,
        bytes,
        document,
    })
}

/// Whether two `catalog_schema` documents have the same engine and relations.
fn same_structure(left: &Value, right: &Value) -> bool {
    left.get("engine") == right.get("engine") && left.get("relations") == right.get("relations")
}

/// The version of the DuckDB of `connection`, without its leading `v`.
fn engine_version(connection: &mut dyn DatabaseConnection) -> Result<String, String> {
    let batches = connection
        .query_arrow("SELECT version()", &[])
        .map_err(|error| error.to_string())?;
    let text = batches
        .first()
        .and_then(|batch| {
            arrow::array::cast::as_string_array(batch.column(0))
                .iter()
                .next()
                .flatten()
                .map(str::to_owned)
        })
        .ok_or_else(|| "DuckDB reports no version".to_owned())?;
    Ok(text.trim_start_matches('v').to_owned())
}

/// The columns of the gold table `physical` at `version`, or at the latest version when
/// `None`, with their storage types.
pub(super) fn gold_columns(
    connection: &mut dyn DatabaseConnection,
    place: Place<'_>,
    version: Option<&VersionRef>,
) -> Result<Vec<SchemaColumn>, String> {
    let (table, physical) = (place.relation(), place.physical);
    let version = place.pinned().or_else(|| version.cloned());
    let Some(version) = version else {
        // sql: identifiers quoted by quote_identifier
        return describe(connection, physical, &format!("SELECT * FROM {table}"), &[]);
    };
    let snapshot: i64 = version
        .as_str()
        .parse()
        .map_err(|_| format!("the version `{}` is not a snapshot", version.as_str()))?;
    // sql: identifiers quoted by quote_identifier
    let sql = format!("SELECT * FROM {table} AT (VERSION => ?)");
    describe(connection, physical, &sql, &[SqlValue::Integer(snapshot)])
}

/// The columns of the table `table` of the main schema of `connection`, with their storage
/// types.
pub(super) fn local_columns(
    connection: &mut dyn DatabaseConnection,
    table: &str,
) -> Result<Vec<SchemaColumn>, String> {
    // sql: identifiers quoted by quote_identifier
    let sql = format!("SELECT * FROM {}", quote_identifier(table));
    describe(connection, table, &sql, &[])
}

/// The columns `sql` returns on `connection`, with their storage types; `name` names the
/// table in the error.
fn describe(
    connection: &mut dyn DatabaseConnection,
    name: &str,
    sql: &str,
    params: &[SqlValue],
) -> Result<Vec<SchemaColumn>, String> {
    let described = connection
        .describe(sql, params)
        .map_err(|error| format!("`{name}` cannot be described: {error}"))?;
    Ok(described
        .into_iter()
        .map(|column| SchemaColumn {
            name: column.name,
            storage_type: column.data_type,
        })
        .collect())
}

/// The `catalog_schema` the previous manifest names, when it can be read.
pub(super) fn previous_schema(
    catalog: &CatalogStore<'_>,
    previous: Option<&MergusManifest>,
) -> Option<(DocumentId, Value)> {
    let manifest = previous?;
    let id = DocumentId {
        origin: manifest.schema_document_id.origin.clone(),
        snapshot: manifest.schema_document_id.snapshot.clone(),
    };
    let bytes = catalog.read_document(DocumentKind::Schema, &id).ok()?;
    let document = serde_json::from_slice(&bytes).ok()?;
    Some((id, document))
}

/// The elements of the list `key` of `value`.
fn members<'v>(value: &'v Value, key: &str) -> impl Iterator<Item = &'v Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// The columns that the relation `name` of the `catalog_schema` `document` declares never null
/// (MG-REQ-0216.3).
pub(super) fn never_null(document: &Value, name: &str) -> BTreeSet<String> {
    members(document, RELATIONS)
        .filter(|relation| relation.get(SOURCE).and_then(Value::as_str) == Some(name))
        .flat_map(|relation| members(relation, COLUMNS))
        .filter(|column| column.get(NULLABLE) == Some(&Value::Bool(false)))
        .filter_map(|column| column.get(NAME).and_then(Value::as_str).map(str::to_owned))
        .collect()
}

/// The `aggregate_build` of each summary of `parts`, whose tokens take the origin of `id`;
/// `built_from` and `verified` list the periods of its base as the state lists them.
fn aggregate_builds(id: &DocumentId, parts: &StateParts<'_>) -> BTreeMap<String, Value> {
    parts
        .builds
        .iter()
        .filter_map(|(name, build)| {
            let value = match build {
                SummaryBuild::Carried(value) => (*value).clone(),
                SummaryBuild::Built {
                    definition_hash,
                    coverage,
                    base,
                    passed,
                } => aggregate_build(
                    &id.origin,
                    &AggregateBuild {
                        definition_hash,
                        coverage_from: coverage.0,
                        coverage_to: coverage.1,
                        built_from: &parts.partitioned.get(*base)?.versions,
                        passed: *passed,
                    },
                ),
            };
            Some((name.clone(), value))
        })
        .collect()
}

/// The build of a summary that step 6 writes as its `aggregate_build` (MG-REQ-0237.8).
pub(super) enum SummaryBuild<'a> {
    /// Built by this publication, from the periods of `base` as the state lists them.
    Built {
        /// The `definition_hash` of its check.
        definition_hash: &'a str,
        /// The earliest and the latest period at its coverage grain.
        coverage: (&'a str, &'a str),
        /// Its base.
        base: &'a str,
        /// Whether its check returned zero rows.
        passed: bool,
    },
    /// Not rebuilt: the `aggregate_build` of the previous state, unchanged (MG-REQ-0237.4).
    Carried(&'a Value),
}

/// What a `catalog_state` holds besides the manifest's tables.
pub(super) struct StateParts<'a> {
    /// The integrity checks that ran.
    pub(super) results: &'a [CheckResult],
    /// The `partitions` of each partitioned relation, by name (MG-REQ-0218.3).
    pub(super) partitioned: &'a BTreeMap<String, Partitioning>,
    /// The build of each summary the state lists, by name.
    pub(super) builds: &'a BTreeMap<String, SummaryBuild<'a>>,
}

/// The `catalog_state` of `tables` at `version`, whose schema is `schema_id`, with the
/// `partitions`, summary builds and integrity checks of `parts`.
///
/// # Errors
///
/// Fails, with a message, when the document cannot be built.
pub(super) fn state(
    environment: &str,
    version: &VersionRef,
    schema_id: &DocumentId,
    tables: &[Table],
    parts: &StateParts<'_>,
) -> Result<(DocumentId, Vec<u8>), String> {
    let results = parts.results;
    let id = document_id(ORIGIN_ENGINE, environment, version.as_str())
        .map_err(|error| error.to_string())?;
    let mut state =
        catalog_state(&id, schema_id, tables, parts.partitioned).map_err(|e| e.to_string())?;
    let builds = aggregate_builds(&id, parts);
    add_aggregate_builds(&mut state, &builds);
    let checks: Vec<CheckState<'_>> = results
        .iter()
        .map(|result| CheckState {
            target: &result.target,
            check: result.kind.name(),
            definition_hash: &result.definition_hash,
            passed: result.status == CheckStatus::Passed,
            sources: &result.sources,
        })
        .collect();
    add_checks(&mut state, &id, tables, &checks).map_err(|error| error.to_string())?;
    Ok((id, canonical_json(&state).into_bytes()))
}

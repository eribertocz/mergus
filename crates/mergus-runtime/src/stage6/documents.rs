//! The catalog documents of a run's publication (MG-REQ-0719.2): the `catalog_schema` of the
//! committed gold tables, kept when its structure did not change, and the `catalog_state`
//! with the integrity checks that ran.

use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter::VersionRef;
use mergus_catalog::{
    CatalogStore, CheckState, DocumentId, DocumentKind, EngineVersion, ManifestId, SchemaColumn,
    SchemaRelation, add_checks, catalog_schema, catalog_state, document_id,
};
use mergus_contracts::canonical_json;
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table};
use mergus_ports::{DatabaseConnection, SqlValue};
use serde_json::Value;

use super::gold::GOLD_ALIAS;
use crate::{CheckResult, CheckStatus, PublicationStep, PublishError};

/// The engine of the gold's origin (MG-REQ-0211.1).
const ORIGIN_ENGINE: &str = "ducklake";

/// The engine that stores the gold relations.
const ENGINE: &str = "duckdb";

/// The manifest the pointer of `environment` names, `None` when it names none.
///
/// # Errors
///
/// Fails when the pointer or the manifest cannot be read.
pub(super) fn previous_manifest(
    catalog: &CatalogStore<'_>,
    environment: &str,
) -> Result<Option<MergusManifest>, PublishError> {
    let step = PublicationStep::Tests;
    let failed = |source| PublishError::Catalog { step, source };
    let Some(id) = catalog.latest(environment).map_err(failed)? else {
        return Ok(None);
    };
    let bytes = catalog.read_manifest(&id).map_err(failed)?;
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|error| PublishError::InvalidDocument {
            reason: format!(
                "the manifest `{}` cannot be read: {error}",
                ManifestId::as_str(&id)
            ),
        })
}

/// A `catalog_schema` built for one publication.
pub(super) struct Schema {
    /// Its identifier.
    pub(super) id: DocumentId,
    /// Its bytes; `None` when it is the previous one, already stored.
    pub(super) bytes: Option<Vec<u8>>,
    /// The document.
    pub(super) document: Value,
}

/// One gold table as the `catalog_schema` describes it.
pub(super) struct Relation<'a> {
    /// Its logical name, the relation's `source`.
    pub(super) name: &'a str,
    /// Its table in the gold catalog.
    pub(super) physical: &'a str,
    /// The columns a blocking `not_null` test names.
    pub(super) not_null: BTreeSet<String>,
}

/// Builds the `catalog_schema` of `relations` at `version`, read on `connection` where the
/// gold catalog is attached. The previous schema, `previous`, is kept when the relations and
/// the engine did not change.
///
/// # Errors
///
/// Fails, with a message, when a table cannot be described.
pub(super) fn schema(
    connection: &mut dyn DatabaseConnection,
    environment: &str,
    version: &VersionRef,
    relations: Vec<Relation<'_>>,
    previous: Option<(DocumentId, Value)>,
) -> Result<Schema, String> {
    let engine = EngineVersion {
        name: ENGINE.to_owned(),
        version: engine_version(connection)?,
    };
    let mut described = Vec::with_capacity(relations.len());
    for relation in relations {
        described.push(SchemaRelation {
            source: relation.name.to_owned(),
            columns: columns(connection, relation.physical, version)?,
            not_null: relation.not_null,
        });
    }
    let id = document_id(ORIGIN_ENGINE, environment, version.as_str())
        .map_err(|error| error.to_string())?;
    let document = catalog_schema(&id, &engine, &described).document;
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

/// The columns of the gold table `physical` at `version`, with their storage types.
fn columns(
    connection: &mut dyn DatabaseConnection,
    physical: &str,
    version: &VersionRef,
) -> Result<Vec<SchemaColumn>, String> {
    let snapshot: i64 = version
        .as_str()
        .parse()
        .map_err(|_| format!("the version `{}` is not a snapshot", version.as_str()))?;
    let table = format!("{}.{}", quote(GOLD_ALIAS), quote(physical));
    // sql: identifiers quoted by quote
    let sql = format!("SELECT * FROM {table} AT (VERSION => ?)");
    let described = connection
        .describe(&sql, &[SqlValue::Integer(snapshot)])
        .map_err(|error| format!("`{physical}` cannot be described: {error}"))?;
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

/// The `catalog_state` of `tables` at `version`, whose schema is `schema_id`, with the
/// integrity checks of `results` that ran.
///
/// # Errors
///
/// Fails, with a message, when the document cannot be built.
pub(super) fn state(
    environment: &str,
    version: &VersionRef,
    schema_id: &DocumentId,
    tables: &[Table],
    results: &[CheckResult],
) -> Result<(DocumentId, Vec<u8>), String> {
    let id = document_id(ORIGIN_ENGINE, environment, version.as_str())
        .map_err(|error| error.to_string())?;
    let mut state =
        catalog_state(&id, schema_id, tables, &BTreeMap::new()).map_err(|e| e.to_string())?;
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

/// `identifier` as a DuckDB quoted identifier.
fn quote(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

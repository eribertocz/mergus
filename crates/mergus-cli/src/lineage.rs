//! `mergus lineage <model[.column]> --upstream|--downstream [--env <name>] [--json]`: the
//! lineage of a model or one of its columns in the current manifest of an environment, with
//! the version each node came from (MG-REQ-1122). It changes nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_adapter_ducklake::{Zone, zone_storage};
use mergus_catalog::{CatalogStore, DocumentId, DocumentKind};
use mergus_contracts::ValidDocument;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::names::catalog::{COLUMNS, NAME, RELATIONS, SOURCE};
use mergus_ops::{Direction, OpsSettings, Traced};
use mergus_project::{
    Configuration, Layout, ModelLanguage, closest_name, read_configuration, read_layout,
};
use mergus_publish::current_manifest;
use serde_json::Value;

use crate::args::Invocation;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::project;
use crate::run::Ports;
use crate::validate::collect;

/// The positional argument: a model, with `.<column>` for one column (MG-REQ-1122.1).
pub(crate) const TARGET: &str = "target";

/// The flag that walks to the inputs.
pub(crate) const UPSTREAM: &str = "--upstream";

/// The flag that walks to the outputs.
pub(crate) const DOWNSTREAM: &str = "--downstream";

/// The code of an unknown model or column (MG-REQ-1122.1).
const UNKNOWN: &str = "MG-1102";

/// The code of an environment that never published (MG-REQ-1229).
const NEVER_PUBLISHED: &str = "MG-1206";

/// What indents a node under the node it is an input or an output of.
const INDENT: &str = "  ";

/// The `mergus_lineage` document of the target of `invocation` in the environment
/// `ports.env` (MG-REQ-1122.5), or the diagnostics that stop the command: the project's
/// configuration, an undeclared environment, which the caller reports (MG-REQ-1206.3),
/// `MG-1206` when the environment never published (MG-REQ-1229), and `MG-1102` for an unknown
/// model or column (MG-REQ-1122.1).
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the project, the manifest, its `catalog_schema` or
/// the ops tables cannot be read, and with [`CliError::Internal`] without an ops database.
pub(crate) fn document(
    ports: &Ports<'_>,
    invocation: &Invocation,
) -> Result<Result<ValidDocument, Vec<Diagnostic>>, CliError> {
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let Some(configuration) = collect(read_configuration(ports.files, &root), &mut diagnostics)?
    else {
        return Ok(Err(diagnostics));
    };
    let Some(layout) = collect(read_layout(ports.files, &root), &mut diagnostics)? else {
        return Ok(Err(diagnostics));
    };
    let (model, column) = match target(invocation, &layout) {
        Ok(target) => target,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    let Ok(seen) = configuration.for_environment(ports.env) else {
        return Ok(Err(diagnostics));
    };
    let read = Read {
        ports,
        root: &root,
        configuration: &seen,
        layout: &layout,
    };
    let manifest = match current(&read)? {
        Ok(manifest) => manifest,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    if let Some(column) = column
        && let Some(diagnostic) = unknown_column(&read, &manifest, model, column)?
    {
        return Ok(Err(vec![diagnostic]));
    }
    let direction = if invocation.flag(UPSTREAM) {
        Direction::Upstream
    } else {
        Direction::Downstream
    };
    walk(&read, &manifest, (model, column), direction).map(Ok)
}

/// The model and the column `invocation` names, or the `MG-1102` diagnostic of a model
/// `layout` does not have (MG-REQ-1122.1).
fn target<'i>(
    invocation: &'i Invocation,
    layout: &Layout,
) -> Result<(&'i str, Option<&'i str>), Vec<Diagnostic>> {
    let target = invocation.value(TARGET).unwrap_or_default();
    let (model, column) = match target.split_once('.') {
        Some((model, column)) => (model, Some(column)),
        None => (target, None),
    };
    let names: Vec<&str> = layout
        .models
        .iter()
        .map(|model| model.name.as_str())
        .collect();
    if names.contains(&model) {
        Ok((model, column))
    } else {
        Err(vec![unknown("model", model, names)])
    }
}

/// The current manifest of the environment, or `MG-1206` when it never published
/// (MG-REQ-1229).
fn current(read: &Read<'_>) -> Result<Result<MergusManifest, Vec<Diagnostic>>, CliError> {
    let env = read.ports.env;
    let manifest = current_manifest(read.ports.files, read.root, read.configuration, env)
        .map_err(|error| CliError::Unreadable(error.to_string()))?;
    Ok(manifest.ok_or_else(|| {
        vec![Diagnostic::of_code(
            NEVER_PUBLISHED,
            format!("the environment `{env}` never published: it has no current manifest"),
        )]
    }))
}

/// What `lineage` read of the project: its ports, root, the configuration its environment
/// sees, and its layout.
struct Read<'r> {
    ports: &'r Ports<'r>,
    root: &'r Path,
    configuration: &'r Configuration,
    layout: &'r Layout,
}

/// The `MG-1102` diagnostic when `column` is not a column of `model` in the `catalog_schema`
/// of `manifest` (MG-REQ-1122.1); `None` when it is.
fn unknown_column(
    read: &Read<'_>,
    manifest: &MergusManifest,
    model: &str,
    column: &str,
) -> Result<Option<Diagnostic>, CliError> {
    let models = published(read.layout);
    let table = models.iter().find(|(_, name)| name.as_str() == model);
    let table = table.map_or(model, |(table, _)| table.as_str());
    let columns = schema_columns(read, manifest, table)?;
    if columns.iter().any(|name| name == column) {
        return Ok(None);
    }
    let given = format!("{model}.{column}");
    let names: Vec<String> = columns
        .iter()
        .map(|name| format!("{model}.{name}"))
        .collect();
    let names = names.iter().map(String::as_str).collect();
    Ok(Some(unknown("column", &given, names)))
}

/// The `mergus_lineage` document of `model` and `column` in `direction`, against the ops
/// tables of the project.
fn walk(
    read: &Read<'_>,
    manifest: &MergusManifest,
    (model, column): (&str, Option<&str>),
    direction: Direction,
) -> Result<ValidDocument, CliError> {
    let models = published(read.layout);
    let polars: BTreeSet<String> = read
        .layout
        .models
        .iter()
        .filter(|model| model.language == ModelLanguage::Python)
        .map(|model| model.name.clone())
        .collect();
    let traced = Traced {
        manifest,
        models: &models,
        polars: &polars,
        model,
        column,
        direction,
    };
    let settings = OpsSettings::of_project(read.root, Some(&read.configuration.project.value));
    let database = read
        .ports
        .ops_database
        .ok_or_else(|| CliError::Internal("no database opens `ops.duckdb`".to_owned()))?;
    mergus_ops::lineage(database, read.ports.files, &settings, &traced)
        .map_err(|error| CliError::Unreadable(error.to_string()))
}

/// The model of each published table of `layout`, by the table's name.
fn published(layout: &Layout) -> BTreeMap<String, String> {
    layout
        .models
        .iter()
        .filter_map(|model| Some((model.published_name()?, model.name.clone())))
        .collect()
}

/// The columns of the relation of `table` in the `catalog_schema` document that `manifest`
/// names, in the gold of the project; none when it has no such relation (MG-REQ-1122.1).
fn schema_columns(
    read: &Read<'_>,
    manifest: &MergusManifest,
    table: &str,
) -> Result<Vec<String>, CliError> {
    let gold = zone_storage(read.configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold)
        .ok_or_else(|| CliError::Internal("the project has no gold zone".to_owned()))?;
    let location = Path::new(&gold.location);
    let location = if location.is_absolute() {
        location.to_path_buf()
    } else {
        read.root.join(location)
    };
    let id = DocumentId {
        origin: manifest.schema_document_id.origin.clone(),
        snapshot: manifest.schema_document_id.snapshot.clone(),
    };
    let unreadable = |reason: String| {
        CliError::Unreadable(format!(
            "the `catalog_schema` of the current manifest: {reason}"
        ))
    };
    let bytes = CatalogStore::local(read.ports.files, &location)
        .read_document(DocumentKind::Schema, &id)
        .map_err(|error| unreadable(error.to_string()))?;
    let schema: Value =
        serde_json::from_slice(&bytes).map_err(|error| unreadable(error.to_string()))?;
    Ok(schema[RELATIONS]
        .as_array()
        .into_iter()
        .flatten()
        .find(|relation| relation[SOURCE] == table)
        .and_then(|relation| relation[COLUMNS].as_array())
        .into_iter()
        .flatten()
        .filter_map(|column| column[NAME].as_str().map(str::to_owned))
        .collect())
}

/// The `MG-1102` diagnostic of the unknown `kind` `given`, naming the closest of `names`
/// (MG-REQ-0359).
fn unknown(kind: &str, given: &str, names: Vec<&str>) -> Diagnostic {
    let closest = closest_name(given, names);
    let mut message = format!("{kind} `{given}` does not exist");
    if let Some(closest) = closest {
        message.push_str(&format!("; did you mean `{closest}`?"));
    }
    let mut diagnostic = Diagnostic::of_code(UNKNOWN, message);
    diagnostic.hint = closest.map(|closest| format!("Use `{closest}`."));
    diagnostic
}

/// The human output of `document`: an indented tree from the root, each node under the
/// node it is an input of (upstream) or an output of (downstream), with its version and its
/// note (MG-REQ-1122.5).
pub(crate) fn tree(document: &ValidDocument) -> String {
    let value = document.value();
    let list = |key: &str| value[key].as_array().cloned().unwrap_or_default();
    let nodes: BTreeMap<String, Value> = list("nodes")
        .into_iter()
        .map(|node| (text(&node["id"]), node))
        .collect();
    let upstream = value["direction"] == "upstream";
    let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for edge in list("edges") {
        let (from, to) = (text(&edge["from"]), text(&edge["to"]));
        let (parent, child) = if upstream { (to, from) } else { (from, to) };
        children.entry(parent).or_default().push(child);
    }
    let mut lines = String::new();
    let mut path = Vec::new();
    branch(
        &text(&value["root"]),
        &nodes,
        &children,
        &mut path,
        &mut lines,
    );
    lines
}

/// Writes the line of `id` at the depth of `path`, then its children; a node already on
/// `path` is not followed again.
fn branch(
    id: &str,
    nodes: &BTreeMap<String, Value>,
    children: &BTreeMap<String, Vec<String>>,
    path: &mut Vec<String>,
    lines: &mut String,
) {
    lines.push_str(&INDENT.repeat(path.len()));
    lines.push_str(id);
    if let Some(node) = nodes.get(id) {
        lines.push_str(&describe(node));
    }
    lines.push('\n');
    if path.iter().any(|seen| seen == id) {
        return;
    }
    path.push(id.to_owned());
    for child in children.get(id).into_iter().flatten() {
        branch(child, nodes, children, path, lines);
    }
    path.pop();
}

/// The version and the note of `node`, each after two spaces.
fn describe(node: &Value) -> String {
    let version = &node["version"];
    let mut words = Vec::new();
    if let Some(data_version) = version["data_version"].as_str() {
        words.push(format!("data_version {data_version}"));
    }
    if let Some(run_id) = version["run_id"].as_str() {
        let mut load = format!("load {run_id}");
        if let Some(finished_at) = version["finished_at"].as_str() {
            load.push_str(&format!(" finished {finished_at}"));
        }
        if let Some(rows) = version["rows"].as_i64() {
            load.push_str(&format!(", {rows} rows"));
        }
        words.push(load);
    }
    if let Some(note) = node["note"].as_str() {
        words.push(format!("({note})"));
    }
    words.iter().map(|word| format!("  {word}")).collect()
}

/// The text of `value`, empty when it is not a string.
fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

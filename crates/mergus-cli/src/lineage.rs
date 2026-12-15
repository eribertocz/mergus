//! `mergus lineage <model[.column]> --upstream|--downstream [--env <name>] [--json]`: the
//! lineage of a model or one of its columns in the current manifest of an environment, with
//! the version each node came from (MG-REQ-1122). It changes nothing.

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::ValidDocument;
use mergus_ops::{Direction, Lineage, OpsSettings, Traced};
use mergus_project::{ModelLanguage, closest_name, read_configuration, read_layout};
use mergus_runtime::current_manifest;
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
/// Fails with [`CliError::Unreadable`] when the project, the manifest or the ops tables cannot
/// be read, and with [`CliError::Internal`] without an ops database.
pub(crate) fn document(
    ports: &Ports<'_>,
    invocation: &Invocation,
) -> Result<Result<ValidDocument, Vec<Diagnostic>>, CliError> {
    let environment = ports.env;
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let Some(configuration) = collect(read_configuration(ports.files, &root), &mut diagnostics)?
    else {
        return Ok(Err(diagnostics));
    };
    let Some(layout) = collect(read_layout(ports.files, &root), &mut diagnostics)? else {
        return Ok(Err(diagnostics));
    };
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
    if !names.contains(&model) {
        return Ok(Err(vec![unknown("model", model, names)]));
    }
    let Ok(seen) = configuration.for_environment(environment) else {
        return Ok(Err(diagnostics));
    };
    let manifest = current_manifest(ports.files, &root, &seen, environment)
        .map_err(|error| CliError::Unreadable(error.to_string()))?;
    let Some(manifest) = manifest else {
        return Ok(Err(vec![Diagnostic::of_code(
            NEVER_PUBLISHED,
            format!("the environment `{environment}` never published: it has no current manifest"),
        )]));
    };
    let models: BTreeMap<String, String> = layout
        .models
        .iter()
        .filter_map(|model| Some((model.published_name()?, model.name.clone())))
        .collect();
    let polars: BTreeSet<String> = layout
        .models
        .iter()
        .filter(|model| model.language == ModelLanguage::Python)
        .map(|model| model.name.clone())
        .collect();
    let direction = if invocation.flag(UPSTREAM) {
        Direction::Upstream
    } else {
        Direction::Downstream
    };
    let traced = Traced {
        manifest: &manifest,
        models: &models,
        polars: &polars,
        model,
        column,
        direction,
    };
    let settings = OpsSettings::of_project(&root, Some(&configuration.project.value));
    let database = ports
        .ops_database
        .ok_or_else(|| CliError::Internal("no database opens `ops.duckdb`".to_owned()))?;
    match mergus_ops::lineage(database, ports.files, &settings, &traced) {
        Ok(Lineage::Document(document)) => Ok(Ok(document)),
        Ok(Lineage::UnknownColumn(columns)) => {
            let given = format!("{model}.{}", column.unwrap_or_default());
            let names: Vec<String> = columns
                .iter()
                .map(|name| format!("{model}.{name}"))
                .collect();
            let names = names.iter().map(String::as_str).collect();
            Ok(Err(vec![unknown("column", &given, names)]))
        }
        Err(error) => Err(CliError::Unreadable(error.to_string())),
    }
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

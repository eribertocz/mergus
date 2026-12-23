//! `mergus diff <from> <to> [--json]`: how the current manifests of two environments differ,
//! in six sections (MG-REQ-1221). It changes nothing and exits 0 whatever the differences.

use std::collections::BTreeMap;
use std::path::Path;

use crate::{DiffError, DiffPorts, DiffProject, diff};
use mergus_contracts::ValidDocument;
use mergus_ops::OpsSettings;
use mergus_project::{read_configuration, read_layout};
use serde_json::Value;

use crate::commands::args::{self, Invocation};
use crate::commands::diagnostic::Diagnostic;
use crate::commands::error::CliError;
use crate::commands::exit;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{Command, FROM_ENV, TO_ENV};
use crate::commands::validate::collect;

/// The code of an environment that `project.toml` does not declare (MG-REQ-1206.3).
const UNDECLARED: &str = "MG-1201";

/// The code of an environment that never published (MG-REQ-1229).
const NEVER_PUBLISHED: &str = "MG-1206";

/// What separates the columns of a line of the human output.
const GAP: &str = "  ";

/// What stands for a value a side does not have.
const NONE: &str = "-";

/// The `mergus_diff` document of the environments `from` and `to` (MG-REQ-1221.8), or the
/// diagnostics that stop the command: the project's configuration, `MG-1201` for an
/// environment the project does not declare (MG-REQ-1206.3), and `MG-1206` for one that
/// never published (MG-REQ-1229).
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when the project, a manifest, a pinned table or the
/// ops tables cannot be read, and with [`CliError::Internal`] without a database.
pub fn document(
    ports: &Ports<'_>,
    from: &str,
    to: &str,
) -> Result<Result<ValidDocument, Vec<Diagnostic>>, CliError> {
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let Some(configuration) = collect(read_configuration(ports.files, &root), &mut diagnostics)?
    else {
        return Ok(Err(diagnostics));
    };
    let undeclared: Vec<Diagnostic> = [from, to]
        .into_iter()
        .filter_map(|environment| configuration.for_environment(environment).err())
        .map(|error| Diagnostic::of_code(UNDECLARED, error.to_string()))
        .collect();
    if !undeclared.is_empty() {
        return Ok(Err(undeclared));
    }
    let models = published_models(ports, &root);
    let missing = |what: &str| CliError::Internal(format!("no database {what}"));
    let diff_ports = DiffPorts {
        files: ports.files,
        database: ports.database.ok_or_else(|| missing("attaches the gold"))?,
        ops_database: ports
            .ops_database
            .ok_or_else(|| missing("opens `ops.duckdb`"))?,
    };
    let ops = OpsSettings::of_project(&root, Some(&configuration.project.value));
    let project = DiffProject {
        root: &root,
        configuration: &configuration,
        ops: &ops,
        models: &models,
    };
    match diff(&diff_ports, &project, from, to) {
        Ok(document) => Ok(Ok(document)),
        Err(error @ DiffError::NeverPublished { .. }) => Ok(Err(vec![Diagnostic::of_code(
            NEVER_PUBLISHED,
            error.to_string(),
        )])),
        Err(error @ DiffError::Unreadable { .. }) => Err(CliError::Unreadable(error.to_string())),
    }
}

/// The model of each published table of the project at `root`; a layout that cannot be read
/// names none, and each table is then its own model.
fn published_models(ports: &Ports<'_>, root: &Path) -> BTreeMap<String, String> {
    read_layout(ports.files, root)
        .map(|layout| {
            layout
                .models
                .iter()
                .filter_map(|model| Some((model.published_name()?, model.name.clone())))
                .collect()
        })
        .unwrap_or_default()
}

/// Runs `diff` on the environments of `invocation` and prints its human output; returns the
/// diagnostics that stop it.
///
/// # Errors
///
/// Fails as [`document`] does, and when the output cannot be written.
pub fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CliError> {
    let from = invocation.value(FROM_ENV).unwrap_or_default();
    let to = invocation.value(TO_ENV).unwrap_or_default();
    match document(ports, from, to)? {
        Ok(document) => output.report(&lines(&document)).map(|()| Vec::new()),
        Err(diagnostics) => Ok(diagnostics),
    }
}

/// The human output of `document`: the six sections in order, Models, Schema, Schema gate,
/// Rows, Tests and Cost, each a title and its lines indented, `none` when it has none
/// (MG-REQ-1221.1).
pub fn lines(document: &ValidDocument) -> String {
    let value = document.value();
    let gate = &value["schema_gate"];
    let cost = &value["cost"];
    let verdict = if gate["differs"].as_bool() == Some(true) {
        "the model hashes differ"
    } else {
        "the model hashes are equal"
    };
    let sections = [
        ("Models", each(value, "models", &["name", "class"])),
        (
            "Schema",
            items(value, "schema").iter().map(column_change).collect(),
        ),
        (
            "Schema gate",
            vec![
                format!("from{GAP}{}", text(&gate["from_model_hash"])),
                format!("to{GAP}{}", text(&gate["to_model_hash"])),
                verdict.to_owned(),
            ],
        ),
        (
            "Rows",
            items(value, "rows").iter().map(table_rows).collect(),
        ),
        ("Tests", items(value, "tests").iter().map(test).collect()),
        (
            "Cost",
            vec![format!(
                "shared {}, others {}, recomputing the others took {} ms",
                cost["shared"], cost["others"], cost["duration_ms"]
            )],
        ),
    ];
    sections
        .into_iter()
        .map(|(title, lines)| section(title, lines))
        .collect()
}

/// A section of the human output: its title, then each line indented, `none` when it has
/// none.
fn section(title: &str, lines: Vec<String>) -> String {
    let mut out = format!("{title}\n");
    if lines.is_empty() {
        out.push_str(GAP);
        out.push_str("none\n");
    }
    for line in lines {
        out.push_str(GAP);
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// The items of the array `member` of `value`.
fn items<'a>(value: &'a Value, member: &str) -> &'a [Value] {
    value[member].as_array().map_or(&[], Vec::as_slice)
}

/// One line per item of the array `member` of `value`: its `fields`, separated by [`GAP`].
fn each(value: &Value, member: &str, fields: &[&str]) -> Vec<String> {
    items(value, member)
        .iter()
        .map(|item| {
            fields
                .iter()
                .map(|field| text(&item[*field]))
                .collect::<Vec<_>>()
                .join(GAP)
        })
        .collect()
}

/// `value` as text, [`NONE`] when it is missing.
fn text(value: &Value) -> String {
    match value {
        Value::Null => NONE.to_owned(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// A column side: its logical type, then `nullable` when it is; [`NONE`] when missing.
fn column(side: &Value) -> String {
    if side.is_null() {
        return NONE.to_owned();
    }
    let mut column = text(&side["logical_type"]);
    if side["nullable"].as_bool() == Some(true) {
        column.push_str(" nullable");
    }
    column
}

/// A line of the schema section: table, column, change, then each side.
fn column_change(change: &Value) -> String {
    [
        text(&change["table"]),
        text(&change["column"]),
        text(&change["change"]),
        format!("{} -> {}", column(&change["from"]), column(&change["to"])),
    ]
    .join(GAP)
}

/// A side of the rows section: its row count and sums, [`NONE`] when missing.
fn rows(side: &Value) -> String {
    if side.is_null() {
        return NONE.to_owned();
    }
    let mut parts = vec![format!("{} rows", text(&side["row_count"]))];
    parts.extend(
        items(side, "sums")
            .iter()
            .map(|sum| format!("sum({}) {}", text(&sum["column"]), text(&sum["sum"]))),
    );
    parts.join(", ")
}

/// A line of the rows section: the table, then each side.
fn table_rows(table: &Value) -> String {
    [
        text(&table["table"]),
        format!("{} -> {}", rows(&table["from"]), rows(&table["to"])),
    ]
    .join(GAP)
}

/// A line of the tests section: model, test, then its status on each side.
fn test(test: &Value) -> String {
    [
        text(&test["model"]),
        text(&test["test"]),
        format!(
            "{} -> {}",
            text(&test["from_status"]),
            text(&test["to_status"])
        ),
    ]
    .join(GAP)
}

/// With `--json`, prints the `mergus_diff` document alone when `diff` does not stop and
/// returns its exit code (MG-REQ-0261.1, MG-REQ-1221.8); `None` otherwise, and the command
/// then runs and reports as any other.
pub fn alone(
    ports: &Ports<'_>,
    arguments: &[String],
    failed: bool,
    output: &mut Output<'_>,
) -> Result<Option<u8>, CliError> {
    let Ok(invocation) = args::parse(arguments) else {
        return Ok(None);
    };
    if failed || invocation.command != Command::Diff || !output.json() {
        return Ok(None);
    }
    let (Some(from), Some(to)) = (invocation.value(FROM_ENV), invocation.value(TO_ENV)) else {
        return Ok(None);
    };
    match document(ports, from, to) {
        Ok(Ok(document)) => {
            output.document(&document)?;
            Ok(Some(exit::SUCCESS))
        }
        Ok(Err(_)) | Err(_) => Ok(None),
    }
}

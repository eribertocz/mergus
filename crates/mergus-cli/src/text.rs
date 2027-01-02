//! What a command made, as text for a person.

mod audit_at;
mod diff;
mod explained;
mod lineage;
mod listing;
mod plan;
mod preview;
mod recorded;
mod schedule;
mod status;
mod versions;
mod why;

use mergus_contracts::generated::mergus_events_v1::{
    CommandResult, Loaded, PythonEnvironment, SecretReference, StoreOpen,
};
use serde_json::Value;

use mergus_contracts::names::BINARY;
use mergus_contracts::{Language, Text, Value as Variable, text};
use mergus_runtime::{Command, Outcome, Setting, catalog_file};

use recorded::recorded;

/// What a person who reads `language` reads of `outcome`, made by `command`.
pub(crate) fn of_outcome(
    command: Option<Command>,
    outcome: &Outcome,
    language: Language,
) -> String {
    match outcome {
        Outcome::Result(result) if result.catalog.is_some() => explained_code(result, language),
        _ => shown(&of(command, outcome), language),
    }
}

/// What the catalog says about the code of `result`, in `language`: a document holds it in
/// English (MG-REQ-1320.1).
fn explained_code(result: &CommandResult, language: Language) -> String {
    let entry = result.catalog.as_ref();
    let text = entry.map(|entry| catalog_file(&entry.code, language).unwrap_or(&entry.text));
    format!("{}\n", text.unwrap_or_default().trim_end_matches('\n'))
}

/// Each of `lines`, in `language`, with its line ending.
fn shown(lines: &[Text], language: Language) -> String {
    let lines = lines.iter().map(|line| line.render(language) + "\n");
    lines.collect()
}

/// The texts of `parts` in one line of a table, with `between` between them.
fn row(parts: Vec<Text>, between: &'static str) -> Text {
    text!("cli-row", parts = Variable::Listed(parts, between))
}

/// The items of `items`, or `none`.
fn list<S: AsRef<str>>(items: &[S]) -> Text {
    if items.is_empty() {
        return text!("cli-none");
    }
    let items: Vec<&str> = items.iter().map(AsRef::as_ref).collect();
    Text::verbatim(items.join(", "))
}

/// The lines of `outcome`, made by `command`.
fn of(command: Option<Command>, outcome: &Outcome) -> Vec<Text> {
    match outcome {
        Outcome::Document(document) => of_document(document.value()),
        // For a host, which reads the same with `--json`.
        Outcome::Pieces(manifest) => vec![Text::verbatim(manifest.to_string())],
        Outcome::Result(result) => of_result(command, result),
        Outcome::Examined { settings, secrets } => settings
            .iter()
            .map(setting)
            .chain(secrets.iter().map(secret))
            .collect(),
        Outcome::Planned {
            plan,
            steps,
            extracted_first,
            stale_upstream,
            joined,
        } => [
            plan::steps(plan, steps),
            plan::others(extracted_first, stale_upstream),
            plan.numbered.iter().map(|line| recorded(line)).collect(),
            joined.clone(),
            plan::sources(plan),
        ]
        .concat(),
        Outcome::Ran {
            computed,
            skipped,
            manifest_id,
        } => vec![ran((*computed, *skipped), manifest_id.as_deref())],
        Outcome::Loaded(Loaded { tables, dry_run }) => vec![loaded(tables, *dry_run)],
        Outcome::Promoted {
            environment,
            source_manifest_id,
            manifest_id,
            tables,
        } => vec![promoted(
            (environment, source_manifest_id),
            manifest_id.as_deref(),
            *tables,
        )],
        _ => of_change(command, outcome),
    }
}

// size: one sentence per kind of change, in one table
/// What a person reads of `outcome`, the files or the state `command` changed.
fn of_change(command: Option<Command>, outcome: &Outcome) -> Vec<Text> {
    match outcome {
        Outcome::Created { paths, dry_run } => match (dry_run, command) {
            (true, _) => verbatim(paths),
            (false, Some(Command::Init)) => next_steps(),
            (false, _) => Vec::new(),
        },
        Outcome::Formatted { changed } => verbatim(changed),
        Outcome::ChainsWhole {
            entries,
            environment,
            manifests,
        } => chains(*entries, environment, *manifests),
        Outcome::BackupWhole { directory } => {
            vec![text!("cli-copy-whole", directory = directory.display())]
        }
        Outcome::CatalogStays => vec![text!("cli-catalog-stays")],
        Outcome::CatalogMoved { lines, kept } => {
            let mut lines = lines.clone();
            if let Some(kept) = kept {
                lines.extend(kept.iter().map(|place| text!("cli-former-catalog", place)));
                lines.push(text!("cli-catalog-moved"));
            }
            lines
        }
        Outcome::Declared { lines, written } => {
            let mut lines = lines.clone();
            if *written {
                lines.push(text!("cli-declared"));
            } else if lines.is_empty() {
                lines.push(text!("cli-declared-nothing"));
            }
            lines
        }
        Outcome::TableRenamed { lines, renamed } => {
            let mut lines = lines.clone();
            if let Some((from, to)) = renamed {
                lines.push(text!("cli-table-renamed", from, to));
            }
            lines
        }
        Outcome::StoreOpens(StoreOpen {
            duckdb,
            python,
            server,
        }) => {
            let mut lines = vec![Text::verbatim("-- DuckDB")];
            lines.extend(verbatim(duckdb));
            lines.push(Text::verbatim("\n# Python"));
            lines.extend(verbatim(python));
            if *server {
                lines.push(text!("cli-store-of-a-server"));
            }
            lines
        }
        Outcome::ScheduleChanged {
            environment,
            paused,
            warning,
        } => schedule_line(environment, *paused, warning.as_ref()),
        _ => Vec::new(),
    }
}

/// Each of `items`, which the user or a program wrote, on a line of its own.
fn verbatim(items: &[String]) -> Vec<Text> {
    items.iter().map(Text::verbatim).collect()
}

/// What a run computed and published (MG-REQ-0710.3, MG-REQ-0719.3).
fn ran((computed, skipped): (usize, usize), manifest: Option<&str>) -> Text {
    match manifest {
        Some(manifest) => text!("cli-ran-published", computed, skipped, manifest),
        None if computed == 0 => text!("cli-ran-unchanged", skipped),
        None => text!("cli-ran", computed, skipped),
    }
}

/// The tables `load` loaded, or would load (MG-REQ-0756.2).
fn loaded(tables: &[String], dry_run: bool) -> Text {
    let names = list(tables);
    match (tables.is_empty(), dry_run) {
        (true, _) => text!("cli-loaded-none"),
        (false, true) => text!("cli-would-load", tables = names),
        (false, false) => text!("cli-loaded", tables = names),
    }
}

/// The `source` environment and manifest `prod` points to now, or would point to, and how many
/// tables that is (MG-REQ-1222.4).
fn promoted((environment, source): (&str, &str), manifest: Option<&str>, tables: usize) -> Text {
    match manifest {
        Some(manifest) => text!("cli-promoted", environment, source, manifest, tables),
        None => text!("cli-would-promote", environment, source, tables),
    }
}

/// The lengths of the chains `audit verify` found whole (MG-REQ-1054.5).
fn chains(entries: usize, environment: &str, manifests: usize) -> Vec<Text> {
    vec![
        text!("cli-audit-entries", count = entries),
        text!("cli-audit-manifests", environment, count = manifests),
    ]
}

/// What `schedule pause` and `schedule resume` changed, after what was wrong with the state
/// they replaced (MG-REQ-0750.2).
fn schedule_line(environment: &str, paused: bool, warning: Option<&Text>) -> Vec<Text> {
    let key = if paused {
        "cli-schedule-paused"
    } else {
        "cli-schedule-resumed"
    };
    let changed = text!(key, environment);
    warning.into_iter().cloned().chain([changed]).collect()
}

/// The lines of the contract document `document`; the document itself, on one line, when it is
/// for programs only, as `mergus_cli` is (MG-REQ-1348).
fn of_document(document: &Value) -> Vec<Text> {
    match document["contract"].as_str().unwrap_or_default() {
        "mergus_status" => status::lines(document),
        "mergus_lineage" => lineage::tree(document),
        "mergus_audit_at" => audit_at::lines(document),
        "mergus_diff" => diff::lines(document),
        "mergus_rollback" => vec![rollback(document)],
        "mergus_run_status" => run_status(document),
        "mergus_why" => why::lines(document),
        "mergus_schedule" => schedule::lines(document),
        "mergus_ui" => vec![written(&document["address"])],
        _ => vec![Text::verbatim(document.to_string())],
    }
}

/// The lines of `result`, made by `command`.
fn of_result(command: Option<Command>, result: &CommandResult) -> Vec<Text> {
    if let Some(models) = &result.models {
        return listing::models(models);
    }
    if let Some(versions) = &result.versions {
        return versions::lines(versions);
    }
    if let Some(examples) = &result.examples {
        return listing::examples(examples);
    }
    if let Some(shown) = &result.preview {
        return preview::lines(shown);
    }
    if let Some(model) = &result.model {
        return explained::lines(model);
    }
    if let Some(python) = &result.python {
        let removed = match command {
            Some(Command::PythonRemove) => removed(python.polars_models),
            _ => None,
        };
        return removed.into_iter().chain(environment(python)).collect();
    }
    Vec::new()
}

/// A value the project works with: `<name>: <value> (<origin>)` (MG-REQ-1309).
fn setting(setting: &Setting) -> Text {
    let Setting {
        name,
        value,
        origin,
    } = setting;
    text!("cli-setting", name, value, origin)
}

/// Where a secret reference resolves: `<name>: environment <variable>`, `<name>: keychain
/// mergus/<name>`, `<name>: file <path>` or `<name>: missing` (MG-REQ-1004.1).
fn secret(reference: &SecretReference) -> Text {
    let SecretReference { name, origin, key } = reference;
    let origin = origin.to_string();
    let key = key.as_deref().unwrap_or_default();
    text!("cli-secret", name, origin, key)
}

/// What `python remove` means for the `models` models of the project with a Polars step
/// (MG-REQ-0683.3).
fn removed(models: i64) -> Option<Text> {
    (models > 0).then(|| text!("cli-python-removed", count = models))
}

/// `shown` for a person: the same content, one line each.
fn environment(shown: &PythonEnvironment) -> Vec<Text> {
    let state = if shown.exists {
        "cli-python-installed"
    } else {
        "cli-python-not-installed"
    };
    let (python, polars) = (&shown.python_version, &shown.polars_version);
    let facts = [
        Some(Text::new(state)),
        Some(text!("cli-python-path", path = &shown.path)),
        python
            .as_ref()
            .map(|it| text!("cli-python-version", version = it)),
        polars
            .as_ref()
            .map(|it| text!("cli-polars-version", version = it)),
        shown
            .bytes
            .map(|it| text!("cli-python-size", bytes = it.to_string())),
        Some(text!("cli-python-models", count = shown.polars_models)),
    ];
    facts.into_iter().flatten().collect()
}

/// The next steps `init` ends with (MG-REQ-1349.3).
fn next_steps() -> Vec<Text> {
    let steps = ["new model first_model", "validate", "plan"];
    let steps = steps.map(|step| Text::verbatim(format!("  {BINARY} {step}")));
    std::iter::once(text!("cli-next-steps"))
        .chain(steps)
        .collect()
}

/// What a rollback did: the withdrawn and the current manifest and when the current one was
/// published (MG-REQ-1226.4); with `--dry-run`, what it would do.
fn rollback(document: &Value) -> Text {
    let member = |name: &str| written(&document[name]);
    let key = if document["dry_run"] == true {
        "cli-would-roll-back"
    } else {
        "cli-rolled-back"
    };
    text!(
        key,
        environment = member("environment"),
        withdrawn = member("withdrawn_manifest_id"),
        current = member("manifest_id"),
        published_at = member("published_at")
    )
}

/// The string `value` of a document as it is, empty when it is none.
fn written(value: &Value) -> Text {
    Text::verbatim(value.as_str().unwrap_or_default())
}

/// The lines of the state of a run (MG-REQ-1316.4).
fn run_status(document: &Value) -> Vec<Text> {
    let status = document["status"].as_str().unwrap_or_default();
    let mut lines = vec![
        text!("cli-run", run_id = written(&document["run_id"])),
        text!("cli-run-status", status),
    ];
    for step in document["current_steps"].as_array().into_iter().flatten() {
        let (model, id) = (written(&step["model"]), written(&step["step_id"]));
        lines.push(text!("cli-run-step", model, id));
    }
    if let Some(code) = document["exit_code"].as_i64() {
        lines.push(text!("cli-run-exit-code", code));
    }
    if document["timed_out"] == true {
        lines.push(text!("cli-run-timed-out"));
    }
    lines
}

#[cfg(test)]
mod tests;

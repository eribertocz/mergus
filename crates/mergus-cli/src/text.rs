//! What a command made, as text for a person.

use mergus_contracts::Text;
mod audit_at;
mod diff;
mod explained;
mod lineage;
mod listing;
mod plan;
mod preview;
mod schedule;
mod status;
mod why;

use std::fmt::Write as _;
use std::path::Path;

use mergus_contracts::generated::mergus_events_v1::{
    CommandResult, PythonEnvironment, SecretReference,
};
use serde_json::Value;

use mergus_contracts::names::BINARY;
use mergus_runtime::{Command, Outcome, Setting};

/// What a person reads of `outcome`, made by `command`.
pub(crate) fn of_outcome(command: Option<Command>, outcome: &Outcome) -> String {
    match outcome {
        Outcome::Document(document) => of_document(document.value()),
        // For a host, which reads the same with `--json`.
        Outcome::Pieces(manifest) => format!("{manifest}\n"),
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
            lines(&plan.numbered),
            lines(joined),
            plan::sources(plan),
        ]
        .concat(),
        Outcome::Ran {
            computed,
            skipped,
            manifest_id,
        } => ran((*computed, *skipped), manifest_id.as_deref()),
        Outcome::Promoted {
            environment,
            source_manifest_id,
            manifest_id,
            tables,
        } => promoted(
            (environment, source_manifest_id),
            manifest_id.as_deref(),
            *tables,
        ),
        _ => of_change(command, outcome),
    }
}

/// What a person reads of `outcome`, the files or the state `command` changed.
fn of_change(command: Option<Command>, outcome: &Outcome) -> String {
    match outcome {
        Outcome::Created { paths, dry_run } => match (dry_run, command) {
            (true, _) => lines(paths),
            (false, Some(Command::Init)) => next_steps(),
            (false, _) => String::new(),
        },
        Outcome::Formatted { changed } => lines(changed),
        Outcome::StateMigrated {
            from,
            to,
            backup,
            changed,
        } => with_paths(
            &state_line((*from, *to), backup.as_deref(), changed),
            changed,
        ),
        Outcome::ProjectMigrated {
            changed, dry_run, ..
        } => with_paths(project_line(changed, *dry_run), changed),
        Outcome::ChainsWhole {
            entries,
            environment,
            manifests,
        } => chains(*entries, environment, *manifests),
        Outcome::BackupWhole { directory } => format!(
            "The copy in {} is complete and can be read.\n",
            directory.display()
        ),
        Outcome::ScheduleChanged {
            environment,
            paused,
            warning,
        } => schedule_line(environment, *paused, warning.as_deref()),
        _ => String::new(),
    }
}

/// Each of `items` on a line of its own.
fn lines(items: &[Text]) -> String {
    items.iter().map(|item| format!("{item}\n")).collect()
}

/// What a run computed and published (MG-REQ-0710.3, MG-REQ-0719.3).
fn ran((computed, skipped): (usize, usize), manifest: Option<&str>) -> String {
    let published = match manifest {
        Some(manifest) => format!("published the manifest {manifest}"),
        None => "nothing was published, the results stay as candidates in work".to_owned(),
    };
    format!("run: {computed} computed, {skipped} skipped; {published}\n")
}

/// The `source` environment and manifest `prod` points to now, or would point to, and how many
/// tables that is (MG-REQ-1222.4).
fn promoted((environment, source): (&str, &str), manifest: Option<&str>, tables: usize) -> String {
    match manifest {
        Some(manifest) => format!(
            "promote: the `{environment}` manifest {source} is now the `prod` manifest \
             {manifest}, pointing to {tables} tables\n"
        ),
        None => format!(
            "promote: `prod` would point to the {tables} tables of the `{environment}` manifest \
             {source}; nothing was changed\n"
        ),
    }
}

/// The lengths of the chains `audit verify` found whole (MG-REQ-1054.5).
fn chains(entries: usize, environment: &str, manifests: usize) -> String {
    let entry = if entries == 1 { "entry" } else { "entries" };
    let plural = if manifests == 1 { "" } else { "s" };
    format!("audit: {entries} {entry}\nmanifests {environment}: {manifests} manifest{plural}\n")
}

/// What `schedule pause` and `schedule resume` changed, after what was wrong with the state
/// they replaced (MG-REQ-0750.2).
fn schedule_line(environment: &str, paused: bool, warning: Option<&str>) -> String {
    let warning = warning.map(|warning| format!("{warning}\n"));
    let verb = if paused { "paused" } else { "resumed" };
    format!(
        "{}the schedule of `{environment}` is {verb}\n",
        warning.unwrap_or_default()
    )
}

/// The lines of the contract document `document`; the document itself, on one line, when it is
/// for programs only, as `mergus_cli` is (MG-REQ-1348).
fn of_document(document: &Value) -> String {
    match document["contract"].as_str().unwrap_or_default() {
        "mergus_status" => status::lines(document),
        "mergus_lineage" => lineage::tree(document),
        "mergus_audit_at" => audit_at::lines(document),
        "mergus_diff" => diff::lines(document),
        "mergus_rollback" => rollback(document),
        "mergus_run_status" => run_status(document),
        "mergus_why" => why::lines(document),
        "mergus_schedule" => schedule::lines(document),
        "mergus_ui" => format!("{}\n", document["address"].as_str().unwrap_or_default()),
        _ => format!("{document}\n"),
    }
}

/// The lines of `result`, made by `command`.
fn of_result(command: Option<Command>, result: &CommandResult) -> String {
    if let Some(models) = &result.models {
        return listing::models(models);
    }
    if let Some(shown) = &result.preview {
        return preview::lines(shown);
    }
    if let Some(entry) = &result.catalog {
        return entry.text.clone();
    }
    if let Some(model) = &result.model {
        return explained::lines(model);
    }
    if let Some(parameters) = &result.parameters {
        return listing::parameters(parameters);
    }
    if let Some(python) = &result.python {
        let mut text = match command {
            Some(Command::PythonRemove) => removed(python.polars_models),
            _ => String::new(),
        };
        text.push_str(&environment(python));
        return text;
    }
    String::new()
}

/// A value the project works with: `<name>: <value> (<origin>)` (MG-REQ-1309).
fn setting(setting: &Setting) -> String {
    format!("{}: {} ({})\n", setting.name, setting.value, setting.origin)
}

/// Where a secret reference resolves: `<name>: environment <variable>`, `<name>: keychain
/// mergus/<name>`, `<name>: file <path>` or `<name>: missing` (MG-REQ-1004.1).
fn secret(reference: &SecretReference) -> String {
    let SecretReference { name, origin, key } = reference;
    match key {
        Some(key) => format!("{name}: {origin} {key}\n"),
        None => format!("{name}: {origin}\n"),
    }
}

/// What `python remove` means for the `models` models of the project with a Polars step
/// (MG-REQ-0683.3).
fn removed(models: i64) -> String {
    match models {
        0 => String::new(),
        1 => "1 model has a Polars step: the environment is downloaded again when it runs\n"
            .to_owned(),
        _ => format!(
            "{models} models have a Polars step: the environment is downloaded again when one of \
             them runs\n"
        ),
    }
}

/// `shown` for a person: the same content, one line each.
fn environment(shown: &PythonEnvironment) -> String {
    let state = if shown.exists {
        "installed"
    } else {
        "not installed"
    };
    let mut text = format!("environment: {state}\npath: {}\n", shown.path);
    // Writing to a `String` cannot fail.
    if let Some(version) = &shown.python_version {
        let _ = writeln!(text, "python: {version}");
    }
    if let Some(version) = &shown.polars_version {
        let _ = writeln!(text, "polars: {version}");
    }
    if let Some(bytes) = shown.bytes {
        let _ = writeln!(text, "size: {bytes} bytes");
    }
    let _ = writeln!(text, "models with a Polars step: {}", shown.polars_models);
    text
}

/// The next steps `init` ends with (MG-REQ-1349.3).
fn next_steps() -> String {
    ["new model first_model", "validate", "plan"]
        .iter()
        .fold("Next steps:\n".to_owned(), |text, step| {
            format!("{text}  {BINARY} {step}\n")
        })
}

/// The first line of a migration of the state from a version to another (MG-REQ-1553.4).
fn state_line((from, to): (u32, u32), backup: Option<&Path>, changed: &[String]) -> String {
    if changed.is_empty() {
        return format!("The state is at state version {to}: nothing to change.");
    }
    match backup {
        Some(backup) => format!(
            "The state went from state version {from} to {to}; its backup is in {}.",
            backup.display()
        ),
        None => format!("The state would go from state version {from} to {to}, changing:"),
    }
}

/// The first line of a rewrite of the project's files (MG-REQ-1554).
fn project_line(changed: &[String], dry_run: bool) -> &'static str {
    match (changed.is_empty(), dry_run) {
        (true, _) => "The project's files hold no deprecated form: nothing to change.",
        (false, true) => "The project's files would change:",
        (false, false) => "The project's files changed:",
    }
}

/// `line`, then each of `paths` on a line of its own.
fn with_paths(line: &str, paths: &[String]) -> String {
    let paths = paths.iter().map(|path| format!("  {path}\n"));
    std::iter::once(format!("{line}\n")).chain(paths).collect()
}

/// What a rollback did: the withdrawn and the current manifest and when the current one was
/// published (MG-REQ-1226.4); with `--dry-run`, what it would do.
fn rollback(document: &Value) -> String {
    let text = |member: &str| document[member].as_str().unwrap_or_default();
    let (environment, withdrawn, current, published_at) = (
        text("environment"),
        text("withdrawn_manifest_id"),
        text("manifest_id"),
        text("published_at"),
    );
    if document["dry_run"] == true {
        format!(
            "rollback: `{environment}` would withdraw the manifest {withdrawn} and point to the \
             manifest {current}, published at {published_at}; nothing was changed\n"
        )
    } else {
        format!(
            "rollback: `{environment}` withdrew the manifest {withdrawn} and points to the \
             manifest {current}, published at {published_at}\n"
        )
    }
}

/// The lines of the state of a run (MG-REQ-1316.4).
fn run_status(document: &Value) -> String {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let mut lines = format!(
        "Run: {}\nStatus: {}\n",
        text(&document["run_id"]),
        text(&document["status"])
    );
    for step in document["current_steps"].as_array().into_iter().flatten() {
        let _ = writeln!(
            lines,
            "Step: {} ({})",
            text(&step["model"]),
            text(&step["step_id"])
        );
    }
    if let Some(code) = document["exit_code"].as_i64() {
        let _ = writeln!(lines, "Exit code: {code}");
    }
    if document["timed_out"] == true {
        lines.push_str("Timed out\n");
    }
    lines
}

#[cfg(test)]
mod tests;

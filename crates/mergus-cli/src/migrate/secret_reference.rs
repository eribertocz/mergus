//! The secret references of a project: the warning of each one written in the deprecated form
//! `secret:<name>` (MG-REQ-1008.2), and `mergus migrate --project`, which rewrites them as
//! inline tables, and every other deprecated form, and keeps every other byte (MG-REQ-1554).

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{ConfigKind, SecretForm, SecretUse, secret_references};
use serde_json::json;

use super::partition_by;
use super::state::{unreadable, unwritable};
use crate::args::Invocation;
use crate::commands::{Command, DRY_RUN};
use crate::diagnostic::{Diagnostic, Location};
use crate::error::CliError;
use crate::output::Output;
use crate::project;
use crate::run::Ports;
use crate::validate::source_line;

/// The code of the warning of a deprecated reference (MG-REQ-1008.2).
const DEPRECATED: &str = "MG-1017";

/// A configuration file that may hold secret references.
struct ProjectFile {
    /// Its path, relative to the project root, with `/`.
    path: String,
    text: String,
    references: Vec<SecretUse>,
}

/// Every secret reference of the project at `root`, in `project.toml`, then in each source
/// file in order.
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when a file cannot be read.
pub(crate) fn references(files: &dyn FileSystem, root: &Path) -> Result<Vec<SecretUse>, CliError> {
    let files = project_files(files, root)?;
    Ok(files.into_iter().flat_map(|file| file.references).collect())
}

/// The warning of each deprecated form of the project of `command`, located at its line:
/// `MG-1017` of a secret reference, then `MG-0641` of a `partition_by` (MG-REQ-0658.2). None
/// for a command that does not give them, or when the project cannot be read, which the
/// command itself reports.
pub(crate) fn deprecated(ports: &Ports<'_>, command: Command) -> Vec<Diagnostic> {
    if !matches!(
        command,
        Command::Validate | Command::Plan | Command::Run | Command::Backfill
    ) {
        return Vec::new();
    }
    let Ok(root) = project::find(ports.environment, ports.files) else {
        return Vec::new();
    };
    let mut warnings: Vec<Diagnostic> = references(ports.files, &root)
        .unwrap_or_default()
        .iter()
        .filter(|used| is_deprecated(used))
        .map(warning)
        .chain(partition_by::warnings(ports.files, &root))
        .collect();
    for warning in &mut warnings {
        warning.source = source_line(ports.files, &root, warning);
    }
    warnings
}

/// The warning `MG-1017` of the deprecated reference `used`.
fn warning(used: &SecretUse) -> Diagnostic {
    Diagnostic {
        location: Some(Location {
            file: used.path.clone(),
            line: Some(used.line),
            column: None,
        }),
        hint: Some(format!(
            "Write `{}`, or run `{} migrate {}`.",
            used.form.text(),
            crate::name::PRODUCT,
            crate::commands::FILES
        )),
        ..Diagnostic::warning_of_code(
            DEPRECATED,
            format!(
                "`{}` line {}: key `{}` holds a secret reference in the deprecated \
                 string form; write `{}`",
                used.path,
                used.line,
                used.key,
                used.form.text()
            ),
        )
    }
}

/// Runs `migrate --project`: rewrites each file that holds a deprecated form, without asking,
/// or with `--dry-run` only lists it. Run again, it changes nothing.
///
/// # Errors
///
/// Fails when no project is found, or a file cannot be read or written.
pub(super) fn rewrite(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<(), CliError> {
    let root = project::find(ports.environment, ports.files)?;
    let mut texts = partition_by::rewritten(ports.files, &root)?;
    for file in project_files(ports.files, &root)? {
        if let Some(text) = rewritten(&file) {
            texts.insert(file.path, text);
        }
    }
    for (path, text) in &texts {
        if !invocation.flag(DRY_RUN) {
            let path = root.join(path);
            ports
                .files
                .write(&path, text.as_bytes())
                .map_err(|error| unwritable(&path, &error))?;
        }
    }
    let changed: Vec<&String> = texts.keys().collect();
    if output.json() {
        output.discard_held();
        return output.passthrough(&json!({ "changed": changed }).to_string());
    }
    let first = match (changed.is_empty(), invocation.flag(DRY_RUN)) {
        (true, _) => "The project's files hold no deprecated form: nothing to change.\n",
        (false, true) => "The project's files would change:\n",
        (false, false) => "The project's files changed:\n",
    };
    let lines = changed.iter().map(|path| format!("  {path}\n"));
    output.report(
        &std::iter::once(first.to_owned())
            .chain(lines)
            .collect::<String>(),
    )
}

/// The text of `file` with each deprecated reference as its table, every other byte kept;
/// `None` when it holds none.
fn rewritten(file: &ProjectFile) -> Option<String> {
    let mut text = file.text.clone();
    let mut found = false;
    // From the last one, so that the bytes of the others stay where they are.
    for used in file.references.iter().rev() {
        if is_deprecated(used) {
            text.replace_range(used.span.clone(), &used.form.text());
            found = true;
        }
    }
    found.then_some(text)
}

fn is_deprecated(used: &SecretUse) -> bool {
    matches!(used.form, SecretForm::Deprecated(_))
}

/// `project.toml` and every `sources/*.toml` of the project at `root`. A file that is not
/// UTF-8 holds no reference: stage 1 reports it.
fn project_files(files: &dyn FileSystem, root: &Path) -> Result<Vec<ProjectFile>, CliError> {
    let mut found = vec![("project.toml".to_owned(), ConfigKind::Project)];
    let sources = root.join("sources");
    if files
        .exists(&sources)
        .map_err(|error| unreadable(&sources, &error))?
    {
        let entries = files
            .list_dir(&sources)
            .map_err(|error| unreadable(&sources, &error))?;
        for entry in entries {
            if entry
                .extension()
                .is_some_and(|extension| extension == "toml")
                && let Some(name) = entry.file_name().and_then(|name| name.to_str())
            {
                found.push((format!("sources/{name}"), ConfigKind::Source));
            }
        }
    }
    let mut read = Vec::with_capacity(found.len());
    for (path, kind) in found {
        let full = root.join(&path);
        let bytes = files
            .read(&full)
            .map_err(|error| unreadable(&full, &error))?;
        if let Ok(text) = String::from_utf8(bytes) {
            read.push(ProjectFile {
                references: secret_references(kind, &path, &text),
                path,
                text,
            });
        }
    }
    Ok(read)
}

//! The secret references of a project: the warning of each one written in the deprecated form
//! `secret:<name>` (MG-REQ-1008.2), and `mergus migrate --project`, which rewrites them as
//! inline tables, and every other deprecated form, and keeps every other byte (MG-REQ-1554).

use std::collections::BTreeMap;
use std::path::Path;

use mergus_ports::{FileSystem, PortError};
use mergus_project::{ConfigKind, SecretForm, SecretUse, secret_references};
use serde_json::json;

use super::state::{unreadable, unwritable};
use super::{checks, partition_by, values};
use crate::commands::args::Invocation;
use crate::commands::diagnostic::{Diagnostic, Location};
use crate::commands::error::CliError;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{Command, DRY_RUN};
use crate::commands::validate::source_line;

/// The code of the warning of a deprecated reference (MG-REQ-1008.2).
const DEPRECATED: &str = "MG-1017";

/// A configuration file that may hold secret references.
struct ProjectFile {
    /// Its path, relative to the project root, with `/`.
    path: String,
    text: String,
    references: Vec<SecretUse>,
}

/// A text file of the project, such as a folder `mergus.toml`.
pub(super) struct TextFile {
    /// Its path, relative to the project root, with `/`.
    pub(super) path: String,
    pub(super) kind: ConfigKind,
    pub(super) text: String,
}

/// Every secret reference of the project at `root`, in `project.toml`, then in each source
/// file in order.
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when a file cannot be read.
pub fn references(files: &dyn FileSystem, root: &Path) -> Result<Vec<SecretUse>, CliError> {
    let files = project_files(files, root)?;
    Ok(files.into_iter().flat_map(|file| file.references).collect())
}

/// The warning of each deprecated form of the project of `command`, located at its line:
/// `MG-1017` of a secret reference, `MG-0641` of a `partition_by` (MG-REQ-0658.2), then
/// `MG-0316` of a duration, window or delete column (MG-REQ-0384.4) and `MG-0807` of a list of
/// `checks` (MG-REQ-0806.6). None for a command that does not give them, or when the project
/// cannot be read, which the command itself reports.
pub fn deprecated(ports: &Ports<'_>, command: Command) -> Vec<Diagnostic> {
    if !matches!(
        command,
        Command::Validate | Command::Plan | Command::Run | Command::Backfill
    ) {
        return Vec::new();
    }
    let Ok(root) = project::find(ports.environment, ports.files) else {
        return Vec::new();
    };
    let texts = config_files(ports.files, &root).unwrap_or_default();
    let names = checks::models(ports.files, &root);
    let mut warnings: Vec<Diagnostic> = references(ports.files, &root)
        .unwrap_or_default()
        .iter()
        .filter(|used| is_deprecated(used))
        .map(warning)
        .chain(partition_by::warnings(ports.files, &root))
        .chain(texts.iter().flat_map(values::warnings))
        .chain(
            texts
                .iter()
                .flat_map(|file| checks::warnings(file, ports.sql_parser, &names)),
        )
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
            crate::commands::name::PRODUCT,
            crate::commands::table::FILES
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
/// or with `--dry-run` only lists it. Run again, it changes nothing. It returns the warning of
/// each list of `checks` it leaves as it is (MG-REQ-0806.6), which `--json` puts in its object.
///
/// # Errors
///
/// Fails when no project is found, or a file cannot be read or written.
pub(super) fn rewrite(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CliError> {
    let root = project::find(ports.environment, ports.files)?;
    let (texts, left) = new_texts(ports, &root)?;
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
        // One object alone (MG-REQ-1554.4): it names the lists left too.
        let mut object = json!({ "changed": changed });
        if !left.is_empty() {
            object["left"] = left.iter().map(|list| list.message.as_str()).collect();
        }
        output.object(&object)?;
        return Ok(Vec::new());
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
    )?;
    Ok(left)
}

/// The new text of each file of the project at `root` that holds a deprecated form, by path,
/// and the warning of each list of `checks` that stays as it is.
///
/// # Errors
///
/// Fails when a file cannot be read, or the parser cannot be reached.
fn new_texts(
    ports: &Ports<'_>,
    root: &Path,
) -> Result<(BTreeMap<String, String>, Vec<Diagnostic>), CliError> {
    let mut texts = partition_by::rewritten(ports.files, root)?;
    for file in project_files(ports.files, root)? {
        if let Some(text) = rewritten(&file) {
            texts.insert(file.path, text);
        }
    }
    let names = checks::models(ports.files, root);
    let mut left = Vec::new();
    for mut file in config_files(ports.files, root)? {
        if let Some(text) = texts.get(&file.path) {
            file.text.clone_from(text);
        }
        let mut changed = values::rewritten(&mut file);
        let (moved, kept) = checks::rewritten(&mut file, ports.sql_parser, &names)?;
        changed |= moved;
        left.extend(kept);
        if changed {
            texts.insert(file.path, file.text);
        }
    }
    Ok((texts, left))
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

/// Every configuration file of the project at `root`: `project.toml`, each source file, then
/// each folder `mergus.toml` in order, without those that are not UTF-8.
///
/// # Errors
///
/// Fails with [`CliError::Unreadable`] when a file cannot be read.
fn config_files(files: &dyn FileSystem, root: &Path) -> Result<Vec<TextFile>, CliError> {
    let mut found: Vec<TextFile> = project_files(files, root)?
        .into_iter()
        .map(|file| TextFile {
            kind: if file.path == "project.toml" {
                ConfigKind::Project
            } else {
                ConfigKind::Source
            },
            path: file.path,
            text: file.text,
        })
        .collect();
    let models = root.join("models");
    if files
        .exists(&models)
        .map_err(|error| unreadable(&models, &error))?
    {
        folder_files(files, &models, "models", &mut found)
            .map_err(|error| unreadable(&models, &error))?;
    }
    Ok(found)
}

/// Adds the `mergus.toml` of the folder at `directory`, named `name` from the root, then those
/// of its subfolders. A directory is an entry the port can list.
fn folder_files(
    files: &dyn FileSystem,
    directory: &Path,
    name: &str,
    found: &mut Vec<TextFile>,
) -> Result<(), PortError> {
    let mut subfolders = Vec::new();
    for entry in files.list_dir(directory)? {
        let entry_name = entry.file_name().unwrap_or_default().to_string_lossy();
        let path = format!("{name}/{entry_name}");
        if files.list_dir(&entry).is_ok() {
            subfolders.push((entry, path));
        } else if entry_name == "mergus.toml"
            && let Ok(text) = String::from_utf8(files.read(&entry)?)
        {
            found.push(TextFile {
                path,
                kind: ConfigKind::Folder,
                text,
            });
        }
    }
    for (entry, path) in subfolders {
        folder_files(files, &entry, &path, found)?;
    }
    Ok(())
}

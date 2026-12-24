//! The deprecated forms of the files of a project: the warning of each one, and their
//! rewriting, which keeps every other byte (MG-REQ-1554). A secret reference written
//! `secret:<name>` (MG-REQ-1008.2) is read here; [`values`], [`partition_by`] and [`checks`]
//! read the others.

mod checks;
mod partition_by;
mod values;

use std::collections::BTreeMap;
use std::path::Path;

use mergus_contracts::Diagnostic;
use mergus_ports::{FileSystem, PortError, SqlParser};
use mergus_project::{ConfigKind, SecretForm, SecretUse, secret_references};

use crate::UpkeepError;
use crate::finding::{deprecated_form, write_or_migrate};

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
pub(crate) struct TextFile {
    /// Its path, relative to the project root, with `/`.
    pub(crate) path: String,
    pub(crate) kind: ConfigKind,
    pub(crate) text: String,
}

/// Every secret reference of the project at `root`, in `project.toml`, then in each source
/// file in order.
///
/// # Errors
///
/// Fails with [`UpkeepError::Unreadable`] when a file cannot be read.
pub fn references(files: &dyn FileSystem, root: &Path) -> Result<Vec<SecretUse>, UpkeepError> {
    let files = project_files(files, root)?;
    Ok(files.into_iter().flat_map(|file| file.references).collect())
}

/// The warning of each deprecated form of the project at `root`, located at its line:
/// `MG-1017` of a secret reference, `MG-0641` of a `partition_by` (MG-REQ-0658.2), then
/// `MG-0316` of a duration, window or delete column (MG-REQ-0384.4) and `MG-0807` of a list of
/// `checks` (MG-REQ-0806.6). A file that cannot be read has none.
#[must_use]
pub fn deprecated(files: &dyn FileSystem, parser: &dyn SqlParser, root: &Path) -> Vec<Diagnostic> {
    let texts = config_files(files, root).unwrap_or_default();
    let names = checks::models(files, root);
    references(files, root)
        .unwrap_or_default()
        .iter()
        .filter(|used| is_deprecated(used))
        .map(warning)
        .chain(partition_by::warnings(files, root))
        .chain(texts.iter().flat_map(values::warnings))
        .chain(
            texts
                .iter()
                .flat_map(|file| checks::warnings(file, parser, &names)),
        )
        .collect()
}

/// The warning `MG-1017` of the deprecated reference `used`.
fn warning(used: &SecretUse) -> Diagnostic {
    let form = used.form.text();
    let message = format!(
        "`{}` line {}: key `{}` holds a secret reference in the deprecated string form; write \
         `{form}`",
        used.path, used.line, used.key
    );
    let at = (used.path.as_str(), used.line);
    deprecated_form(DEPRECATED, at, message, write_or_migrate(&form))
}

/// The rewriting of the files of a project (MG-REQ-1554).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rewriting {
    /// The path of each file that changed, or would change, sorted.
    pub changed: Vec<String>,
    /// The warning of each list of `checks` that stays as it is (MG-REQ-0806.6).
    pub left: Vec<Diagnostic>,
}

/// Rewrites each file of the project at `root` that holds a deprecated form; with `dry_run`,
/// only says which. Run again, it changes nothing (MG-REQ-1554).
///
/// # Errors
///
/// Fails when a file cannot be read or written, or the parser cannot be reached.
pub fn rewrite(
    files: &dyn FileSystem,
    parser: &dyn SqlParser,
    root: &Path,
    dry_run: bool,
) -> Result<Rewriting, UpkeepError> {
    let (texts, left) = new_texts(files, parser, root)?;
    if !dry_run {
        for (path, text) in &texts {
            let path = root.join(path);
            files
                .write(&path, text.as_bytes())
                .map_err(|error| UpkeepError::unwritable(&path, &error))?;
        }
    }
    Ok(Rewriting {
        changed: texts.into_keys().collect(),
        left,
    })
}

/// The new text of each file of the project at `root` that holds a deprecated form, by path,
/// and the warning of each list of `checks` that stays as it is.
///
/// # Errors
///
/// Fails when a file cannot be read, or the parser cannot be reached.
fn new_texts(
    files: &dyn FileSystem,
    parser: &dyn SqlParser,
    root: &Path,
) -> Result<(BTreeMap<String, String>, Vec<Diagnostic>), UpkeepError> {
    let mut texts = partition_by::rewritten(files, root)?;
    for file in project_files(files, root)? {
        if let Some(text) = rewritten(&file) {
            texts.insert(file.path, text);
        }
    }
    let names = checks::models(files, root);
    let mut left = Vec::new();
    for mut file in config_files(files, root)? {
        if let Some(text) = texts.get(&file.path) {
            file.text.clone_from(text);
        }
        let mut changed = values::rewritten(&mut file);
        let (moved, kept) = checks::rewritten(&mut file, parser, &names)?;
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
fn project_files(files: &dyn FileSystem, root: &Path) -> Result<Vec<ProjectFile>, UpkeepError> {
    let mut found = vec![("project.toml".to_owned(), ConfigKind::Project)];
    let sources = root.join("sources");
    if files
        .exists(&sources)
        .map_err(|error| UpkeepError::unreadable(&sources, &error))?
    {
        let entries = files
            .list_dir(&sources)
            .map_err(|error| UpkeepError::unreadable(&sources, &error))?;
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
            .map_err(|error| UpkeepError::unreadable(&full, &error))?;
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
/// Fails with [`UpkeepError::Unreadable`] when a file cannot be read.
fn config_files(files: &dyn FileSystem, root: &Path) -> Result<Vec<TextFile>, UpkeepError> {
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
        .map_err(|error| UpkeepError::unreadable(&models, &error))?
    {
        folder_files(files, &models, "models", &mut found)
            .map_err(|error| UpkeepError::unreadable(&models, &error))?;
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

//! The configuration files `project.toml`, `code/sources/*.toml` and folder `mergus.toml`: TOML 1.0
//! validated by their JSON Schemas (MG-REQ-0316), literal values only (MG-REQ-0364), secrets
//! by reference only (MG-REQ-0320), canonical
//! JSON (MG-REQ-0318), the effective options of each model (MG-REQ-0332), and the configuration each environment sees (MG-REQ-1206).

mod cache;
mod convert;
mod cron;
mod duration;
mod environments;
mod folder;
mod limits;
mod options;
mod reference;
mod schedule;
mod schema;
mod secret;
mod warehouse;

pub use cache::{dev_folder, work_folder};
pub use cron::Cron;
pub use environments::{DEFAULT_PROMOTION_BRANCH, PROD, UndeclaredEnvironment, catalog_of, is_dev};
pub use limits::{ProjectLimits, parse_positive, parse_wall_time};
use mergus_contracts::text;
pub use options::{Effective, ModelOptions, Origin, Setting, is_when_or_how, read_model_options};
pub use reference::{SecretForm, SecretUse, secret_references};
pub use schedule::{
    DEFAULT_EVERY, DEFAULT_PAUSE_AFTER, DEFAULT_TIME_ZONE, Schedule, Trigger, TriggerKind,
    TriggerLoad, VersionName,
};
pub use secret::secrets_of;
pub use warehouse::{CODE, Catalog, MERGUS, Warehouse, plain};

pub(crate) use convert::key_order;
pub(crate) use folder::parent;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mergus_ports::FileSystem;
use serde_json::Value;

use crate::{LayoutError, ProjectError};

/// The kind of a configuration file, which chooses its schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ConfigKind {
    /// `project.toml`.
    Project,
    /// A `code/sources/<source>.toml` file.
    Source,
    /// A folder `mergus.toml` under `models/`.
    Folder,
}

impl ConfigKind {
    /// Returns the text of the JSON Schema of this kind of file (MG-REQ-0361).
    #[must_use]
    pub fn schema(self) -> &'static str {
        match self {
            Self::Project => include_str!("../../schemas/project.schema.json"),
            Self::Source => include_str!("../../schemas/source.schema.json"),
            Self::Folder => include_str!("../../schemas/folder.schema.json"),
        }
    }

    /// Returns the path of the schema, relative to the repository root.
    #[must_use]
    pub fn schema_path(self) -> &'static str {
        match self {
            Self::Project => "crates/mergus-project/schemas/project.schema.json",
            Self::Source => "crates/mergus-project/schemas/source.schema.json",
            Self::Folder => "crates/mergus-project/schemas/folder.schema.json",
        }
    }

    /// Returns the `$id` of the schema.
    #[must_use]
    pub fn schema_id(self) -> &'static str {
        match self {
            Self::Project => "https://mergus.dev/schemas/project.schema.json",
            Self::Source => "https://mergus.dev/schemas/source.schema.json",
            Self::Folder => "https://mergus.dev/schemas/folder.schema.json",
        }
    }
}

/// A valid configuration file.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigFile {
    /// The path of the file, relative to the project root, separated by `/`.
    pub path: String,
    /// The JSON of the file (MG-REQ-0365). A secret reference is the text of its inline
    /// table: [`SecretForm::text`].
    pub value: Value,
    /// Its canonical JSON (RFC 8785), from which fingerprints are computed (MG-REQ-0318).
    pub canonical: String,
}

/// A source, declared in its own file (MG-REQ-0306).
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// The source name: the stem of `code/sources/<source>.toml`.
    pub name: String,
    /// Its configuration file.
    pub file: ConfigFile,
}

/// The configuration of a project.
#[derive(Clone, Debug, PartialEq)]
pub struct Configuration {
    /// `project.toml`.
    pub project: ConfigFile,
    /// The sources, in the sorted order of their files.
    pub sources: Vec<Source>,
    /// The folder of the store that an environment of one person has for itself, outside the
    /// project (MG-REQ-1205.1); `None` in every other environment.
    pub own_store: Option<PathBuf>,
    /// The environment that sees it, whose `[warehouse]` is the one in use (MG-REQ-1206.2); `None`
    /// before one is selected.
    pub environment: Option<String>,
}

impl Configuration {
    /// The `interpreter` of `[python]` of `project.toml`, as written: the Python used instead
    /// of the managed environment (MG-REQ-0682); `None` when unset.
    #[must_use]
    pub fn python_interpreter(&self) -> Option<&str> {
        self.project
            .value
            .get("python")
            .and_then(|python| python.get("interpreter"))
            .and_then(Value::as_str)
    }
}

/// Reads and validates `project.toml` and every `code/sources/*.toml` of the project at `root`.
///
/// # Errors
///
/// Fails with [`LayoutError::Port`] when a file cannot be read, [`LayoutError::Schema`] when
/// a bundled schema is broken, and [`LayoutError::Invalid`] with every problem found, file by
/// file, each file's problems ordered by line, code and key.
pub fn read_configuration(
    files: &dyn FileSystem,
    root: &Path,
) -> Result<Configuration, LayoutError> {
    let mut read = read_files(files, root)?;
    let project = read.project_problems;
    let sources = read.broken.into_values().flatten();
    let mut problems: Vec<ProjectError> = project.into_iter().chain(sources).collect();
    problems.append(&mut read.schedule_problems);
    match read.project {
        Some(project) if problems.is_empty() => Ok(configuration(project, read.sources)),
        _ => Err(LayoutError::Invalid(problems)),
    }
}

/// The configuration of a project whose connections with an error are set apart, so that the
/// others load (MG-REQ-0756.3).
#[derive(Clone, Debug, PartialEq)]
pub struct Loadable {
    /// The configuration, without the connections that have an error.
    pub configuration: Configuration,
    /// What is wrong in each other connection, by its name.
    pub broken: BTreeMap<String, Vec<ProjectError>>,
}

/// Reads `project.toml` and every connection of the project at `root`, as
/// [`read_configuration`] does, but an error of a connection stops that connection alone.
///
/// # Errors
///
/// Fails with [`LayoutError::Port`] and [`LayoutError::Schema`] as [`read_configuration`] does,
/// and with [`LayoutError::Invalid`] for the problems of `project.toml`.
pub fn read_loadable(files: &dyn FileSystem, root: &Path) -> Result<Loadable, LayoutError> {
    let mut read = read_files(files, root)?;
    let mut problems = read.project_problems;
    if read.broken.is_empty() {
        // A trigger can name a table of a connection that cannot be read.
        problems.append(&mut read.schedule_problems);
    }
    let Some(project) = read.project.filter(|_| problems.is_empty()) else {
        return Err(LayoutError::Invalid(problems));
    };
    let mut loadable = Loadable {
        configuration: configuration(project, read.sources),
        broken: read.broken,
    };
    let text = |path: &str| {
        let bytes = files.read(&root.join(path)).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    };
    for problem in loadable.configuration.repeated_tables(&text) {
        let sources = &mut loadable.configuration.sources;
        if let Some(index) = sources
            .iter()
            .position(|source| source.file.path == problem.path())
        {
            let source = sources.remove(index);
            loadable
                .broken
                .entry(source.name)
                .or_default()
                .push(problem);
        }
    }
    Ok(loadable)
}

/// The configuration of every environment.
fn configuration(project: ConfigFile, sources: Vec<Source>) -> Configuration {
    Configuration {
        project,
        sources,
        own_store: None,
        environment: None,
    }
}

/// The configuration files of a project, and what is wrong in each.
struct Files {
    project: Option<ConfigFile>,
    project_problems: Vec<ProjectError>,
    /// The connections without an error.
    sources: Vec<Source>,
    broken: BTreeMap<String, Vec<ProjectError>>,
    /// What is wrong in `[schedule]` and `[[triggers]]`.
    schedule_problems: Vec<ProjectError>,
}

/// Reads and validates each configuration file of the project at `root`.
fn read_files(files: &dyn FileSystem, root: &Path) -> Result<Files, LayoutError> {
    let mut read = Files {
        project: None,
        project_problems: Vec::new(),
        sources: Vec::new(),
        broken: BTreeMap::new(),
        schedule_problems: Vec::new(),
    };
    let problems = &mut read.project_problems;
    let path = "code/project.toml";
    read.project = read_file(files, root, path, ConfigKind::Project, problems)?;
    let directory = root.join("code/sources");
    if files.exists(&directory)? {
        for entry in files.list_dir(&directory)? {
            let Some(name) = source_name(&entry) else {
                continue;
            };
            let path = format!("code/sources/{name}.toml");
            let mut problems = Vec::new();
            match read_file(files, root, &path, ConfigKind::Source, &mut problems)? {
                Some(file) => read.sources.push(Source { name, file }),
                None => {
                    read.broken.insert(name, problems);
                }
            }
        }
    }
    if let Some(project) = &read.project {
        let text = files.read(&root.join(path))?;
        let text = String::from_utf8_lossy(&text);
        let found = &mut read.schedule_problems;
        schedule::check(&text, &project.value, &read.sources, found);
        sort_problems(found);
    }
    Ok(read)
}

/// The stem of a `.toml` file of `sources/`.
fn source_name(entry: &Path) -> Option<String> {
    let is_toml = entry
        .extension()
        .is_some_and(|extension| extension == "toml");
    let stem = entry.file_stem()?.to_str()?;
    is_toml.then(|| stem.to_owned())
}

fn read_file(
    files: &dyn FileSystem,
    root: &Path,
    path: &str,
    kind: ConfigKind,
    problems: &mut Vec<ProjectError>,
) -> Result<Option<ConfigFile>, LayoutError> {
    let bytes = files.read(&root.join(path))?;
    let mut found = Vec::new();
    let file = parse(kind, path, &bytes, &mut found)?;
    sort_problems(&mut found);
    let valid = found.is_empty();
    problems.append(&mut found);
    Ok(file.filter(|_| valid))
}

/// Sorts the problems of one file by a total order: line, then code, then key path, so that
/// their order does not depend on the order they were found in (MG-REQ-0005).
pub(crate) fn sort_problems(problems: &mut [ProjectError]) {
    problems.sort_by(|left, right| {
        (left.line(), left.code(), left.key()).cmp(&(right.line(), right.code(), right.key()))
    });
}

/// Reads `text`, the TOML document of the file `path`, as JSON with the mapping of
/// MG-REQ-0365, without checking it against any schema.
///
/// # Errors
///
/// Fails with every problem found when `text` is not TOML 1.0 or a value cannot be mapped.
pub fn toml_to_json(path: &str, text: &str) -> Result<Value, Vec<ProjectError>> {
    let mut problems = Vec::new();
    match convert::convert(path, text, &mut problems) {
        Some(converted) if problems.is_empty() => Ok(converted.value),
        _ => Err(problems),
    }
}

/// Returns the line, from 1, of the key at `keys`, a path of table keys from the root of
/// `text`, the TOML document of a configuration file: the line the key is written on, in a
/// table header, a dotted key or an inline table. `None` when `keys` is empty, the file does
/// not hold that key, or `text` is not TOML 1.0. Other crates locate their problems with it
/// rather than parsing TOML themselves (MG-REQ-0186).
#[must_use]
pub fn key_line(text: &str, keys: &[&str]) -> Option<usize> {
    let converted = convert::convert("", text, &mut Vec::new())?;
    let path: Vec<convert::Segment> = keys
        .iter()
        .map(|key| convert::Segment::Key((*key).to_owned()))
        .collect();
    converted.lines.get(&path).map(|lines| lines.key)
}

/// Parses the bytes of one configuration file of `kind`.
fn parse(
    kind: ConfigKind,
    path: &str,
    bytes: &[u8],
    problems: &mut Vec<ProjectError>,
) -> Result<Option<ConfigFile>, LayoutError> {
    let Some(text) = utf8(path, bytes, problems) else {
        return Ok(None);
    };
    let Some(mut converted) = convert::convert(path, text, problems) else {
        return Ok(None);
    };
    schema::validate(kind, path, &converted, problems)?;
    duration::check(kind, path, text, &converted, problems);
    reference::check(kind, path, &mut converted, problems);
    let canonical = mergus_contracts::canonical_json(&converted.value);
    Ok(Some(ConfigFile {
        path: path.to_owned(),
        value: converted.value,
        canonical,
    }))
}

/// The text of a configuration file, or `None` with a problem when it is not UTF-8.
fn utf8<'a>(path: &str, bytes: &'a [u8], problems: &mut Vec<ProjectError>) -> Option<&'a str> {
    let text = std::str::from_utf8(bytes).ok();
    if text.is_none() {
        problems.push(ProjectError::InvalidToml {
            path: path.to_owned(),
            line: 1,
            message: text!("project-file-not-utf8"),
        });
    }
    text
}

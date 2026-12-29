//! The project whose catalog moves: its `project.toml`, what remembers the former catalog, and what
//! a person is told (MG-REQ-0535).

use std::path::Path;

use mergus_contracts::hash::sha256_hex;
use mergus_contracts::{Diagnostic, Text, Told, text};
use mergus_ports::{Clock, Database, FileSystem, PortError};
use mergus_project::{Catalog, Configuration, SecretForm, catalog_of, toml_to_json};
use serde_json::{Value, json};

use super::{Copied, Moving, NOT_MOVED, Side, former_files, wait_for_move, with_catalog};
use crate::UpkeepError;

/// The file that says which secret opens the PostgreSQL that holds a former catalog, for `doctor`.
const FORMER: &str = "mergus/operations/former-postgresql.json";

/// A project between two catalogs.
#[derive(Clone, Copy)]
pub struct ProjectMove<'a> {
    /// The files of the project.
    pub files: &'a dyn FileSystem,
    /// Its folder.
    pub root: &'a Path,
    /// Its configuration with the catalog it had.
    pub from: &'a Configuration,
    /// The same with the new one, and the text of `project.toml` that names it.
    pub to: &'a Configuration,
    /// The text.
    pub text: &'a str,
}

impl ProjectMove<'_> {
    /// What names the project and its folder in a copy not in use ([`Moving::mark`]).
    #[must_use]
    pub fn mark(&self) -> String {
        let project = format!("{} {}", self.from.name(), self.root.display());
        format!(
            "mergus: a copy not in use, of {}",
            sha256_hex(project.as_bytes())
        )
    }

    /// Writes `project.toml`, whole or not at all.
    ///
    /// # Errors
    ///
    /// Fails when it cannot be written: the project has the catalog it had.
    pub fn write(&self) -> Result<(), UpkeepError> {
        let file = &self.from.project.path;
        let path = self.root.join(file);
        let new = path.with_extension("toml.new");
        self.files
            .write(&new, self.text.as_bytes())
            .and_then(|()| self.files.sync_file(&new))
            .and_then(|()| self.files.rename(&new, &path))
            .map_err(|error: PortError| UpkeepError::unwritable(Path::new(file), error.text()))
    }

    /// Keeps the reference of the PostgreSQL that holds a former catalog, so that `doctor` finds
    /// it, and whether it was `renamed`.
    ///
    /// # Errors
    ///
    /// Fails when it cannot be written.
    pub fn remember(&self, renamed: bool) -> Result<(), UpkeepError> {
        let Catalog::Postgres { secret } = self.from.warehouse(self.root).catalog else {
            return Ok(());
        };
        let path = self.root.join(FORMER);
        let text = json!({ "catalog": secret, "renamed": renamed }).to_string();
        self.files
            .create_dir_all(path.parent().unwrap_or(self.root))
            .and_then(|()| self.files.write(&path, text.as_bytes()))
            .map_err(|error| UpkeepError::unwritable(Path::new(FORMER), error.text()))
    }

    /// Renames the former side of `moving`, and returns where it is kept. The new one is in use:
    /// one that keeps its name is only told.
    #[must_use]
    pub fn retire(&self, moving: &Moving<'_>) -> (Vec<String>, Option<Diagnostic>) {
        match moving.retire() {
            Ok(kept) => (kept.iter().map(|place| self.shown(place)).collect(), None),
            Err(error) => {
                let warning = Diagnostic::warning_of_code(NOT_MOVED, error.text());
                (Vec::new(), Some(warning))
            }
        }
    }

    /// What is copied and where.
    #[must_use]
    pub fn lines(&self, copied: Copied) -> Vec<Text> {
        let name = |configuration: &Configuration| {
            self.shown(&configuration.warehouse(self.root).catalog.name())
        };
        vec![
            text!(
                "upkeep-move-from-to",
                from = name(self.from),
                to = name(self.to)
            ),
            text!(
                "upkeep-move-copies",
                tables = copied.tables,
                versions = copied.versions,
                files = copied.files,
                operations = copied.operations
            ),
        ]
    }

    /// `place`, from the folder of the project when it is in it (MG-REQ-0538.3).
    fn shown(&self, place: &str) -> String {
        let path = Path::new(place);
        path.strip_prefix(self.root)
            .map_or_else(|_| place.to_owned(), |path| path.display().to_string())
    }
}

/// Writes in `configuration` the reference `catalog` of a catalog in PostgreSQL, as a configuration
/// holds it, or SQLite.
pub fn set_catalog(configuration: &mut Configuration, catalog: Option<&str>) {
    let value = &mut configuration.project.value;
    let prod = "/environments/prod/warehouse";
    // The table in use, as `catalog_of` reads it.
    let table = match value.pointer(prod) {
        Some(_) => value.pointer_mut(prod),
        None => value.get_mut("warehouse"),
    };
    let catalog = json!(catalog.unwrap_or("sqlite"));
    match table {
        Some(table) => table["catalog"] = catalog,
        None => value["warehouse"] = json!({ "catalog": catalog }),
    }
}

/// The secret of the PostgreSQL that holds a former catalog of the project at `root`, and whether
/// that one was renamed.
#[must_use]
pub fn remembered(files: &dyn FileSystem, root: &Path) -> Option<(String, bool)> {
    let bytes = files.read(&root.join(FORMER)).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    let renamed = value["renamed"].as_bool().unwrap_or(true);
    Some((value["catalog"].as_str()?.to_owned(), renamed))
}

/// The text of `project.toml` with the catalog of `secret`, and the configuration it gives; `None`
/// when a person must write it.
///
/// # Errors
///
/// Fails when it cannot be read.
pub fn moved_project(
    files: &dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
    secret: Option<&str>,
) -> Result<Option<(String, Configuration)>, UpkeepError> {
    let path = root.join(&configuration.project.path);
    let bytes = files
        .read(&path)
        .map_err(|error| UpkeepError::unreadable(&path, error.text()))?;
    let data = configuration.warehouse(root).data;
    let data = data.strip_prefix(root).unwrap_or(&data);
    let data = data.display().to_string().replace('\\', "/");
    let Some(text) = with_catalog(&String::from_utf8_lossy(&bytes), secret, &data) else {
        return Ok(None);
    };
    let mut moved = configuration.clone();
    // The configuration holds a reference as text (MG-REQ-1002).
    let form = secret.and_then(|secret| SecretForm::of_value(&json!({ "secret": secret })));
    set_catalog(&mut moved, form.map(|form| form.text()).as_deref());
    if secret.is_some() {
        moved.project.value["warehouse"]["data"] = json!(data);
    }
    Ok(Some((text, moved)))
}

/// Whether the catalog of the project at `root`, read as `configuration`, moves or moved since it
/// was read (MG-REQ-0535.1): waits for the move, and then that catalog is a former one. `work` is
/// the work folder of the project.
#[must_use]
pub fn moved_since(
    (files, clock): (&dyn FileSystem, &dyn Clock),
    (root, work): (&Path, &Path),
    configuration: &Configuration,
) -> bool {
    let ended = wait_for_move(files, clock, work);
    let catalog = |value: &Value| catalog_of(value).and_then(SecretForm::of_value);
    let file = &configuration.project.path;
    let now = files
        .read(&root.join(file))
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|text| toml_to_json(file, &text).ok());
    let same = now.is_none_or(|now| catalog(&now) == catalog(&configuration.project.value));
    !ended || !same
}

/// The former catalogs and operations of the project at `root`, each with its size when it can be
/// known (MG-REQ-0535.5). `side` gives the side of a configuration.
#[must_use]
pub fn former(
    (files, database): (&dyn FileSystem, Option<&dyn Database>),
    root: &Path,
    configuration: &Configuration,
    side: impl FnOnce(&Configuration) -> Option<Side>,
) -> Vec<(String, Option<u64>)> {
    let location = configuration.warehouse(root).location;
    let operations = root.join("mergus/operations");
    let mut found: Vec<_> = former_files(files, &[&location, &operations])
        .into_iter()
        .map(|(path, size)| {
            let path = path.strip_prefix(root).unwrap_or(&path);
            (path.display().to_string(), Some(size))
        })
        .collect();
    let Some((secret, _)) = remembered(files, root) else {
        return found;
    };
    let mut there = configuration.clone();
    set_catalog(&mut there, Some(&secret));
    let schemas = side(&there)
        .zip(database)
        .and_then(|(side, database)| side.former_schemas(database).ok());
    match schemas {
        Some(schemas) => found.extend(
            schemas
                .into_iter()
                .map(|(name, size)| (format!("{secret}: {name}"), u64::try_from(size).ok())),
        ),
        // PostgreSQL cannot be asked.
        None => found.push((secret, None)),
    }
    found
}

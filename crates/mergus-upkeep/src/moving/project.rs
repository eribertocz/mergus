//! The project whose catalog moves: its `project.toml`, what remembers the former catalog, and what
//! a person is told (MG-REQ-0535).

use std::path::Path;

use mergus_contracts::generated::mergus_events_v1::{self, CatalogMove};
use mergus_contracts::hash::sha256_hex;
use mergus_contracts::{Diagnostic, Text, Told, text};
use mergus_load::written;
use mergus_ports::{Clock, Database, FileSystem, PortError};
use mergus_project::{Catalog, Configuration, SecretForm, catalog_of, toml_to_json};
use serde_json::{Value, json};

use super::{
    Copied, MoveError, Moving, NOT_MOVED, Side, failed, former_files, wait_for_move, with_catalog,
};
use crate::UpkeepError;

/// The file that says which secret opens the PostgreSQL that holds a former catalog, for `doctor`.
const FORMER: &str = "mergus/operations/former-postgresql.json";

/// The file that says which catalog `project.toml` was about to name: from then on that one is in
/// use, and it still has the mark of a copy that no project uses (MG-REQ-0535.3).
const NAMING: &str = "mergus/operations/moving";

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

    /// Writes `project.toml`, whole or not at all, once a file of the project says which catalog
    /// it is about to name.
    ///
    /// # Errors
    ///
    /// Fails when it cannot be written: the project has the catalog it had.
    pub fn write(&self) -> Result<(), UpkeepError> {
        self.keep(NAMING, &self.to.warehouse(self.root).catalog.name())?;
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
        let text = json!({ "catalog": secret, "renamed": renamed }).to_string();
        self.keep(FORMER, &text)
    }

    /// Writes `text` in the file `name` of the project.
    fn keep(&self, name: &str, text: &str) -> Result<(), UpkeepError> {
        let path = self.root.join(name);
        self.files
            .create_dir_all(path.parent().unwrap_or(self.root))
            .and_then(|()| self.files.write(&path, text.as_bytes()))
            .map_err(|error| UpkeepError::unwritable(Path::new(name), error.text()))
    }

    /// Renames the former side of `moving`, and returns where it is kept. The new one is in use:
    /// one that keeps its name is only told.
    #[must_use]
    pub fn retire(&self, moving: &Moving<'_>) -> (Vec<String>, Option<Diagnostic>) {
        let retired = moving
            .to
            .used(moving.database, self.files)
            .and_then(|()| named(self.files, self.root))
            .and_then(|()| moving.retire());
        match retired {
            Ok(kept) => (kept.iter().map(|place| self.shown(place)).collect(), None),
            Err(error) => {
                let reason: Text = match &error {
                    MoveError::Failed { source, .. } => source.text(),
                    other => other.text(),
                };
                let text = text!("upkeep-move-former-stays", reason);
                let warning = Diagnostic::warning_of_code(NOT_MOVED, text);
                (Vec::new(), Some(warning))
            }
        }
    }

    /// The move of the two catalogs, each opened by `side`.
    ///
    /// # Errors
    ///
    /// Fails as `side` does.
    pub fn moving<'b, E>(
        &'b self,
        database: &'b dyn Database,
        clock: &'b dyn Clock,
        side: impl Fn(&Configuration) -> Result<Side, E>,
    ) -> Result<Moving<'b>, E> {
        Ok(Moving {
            database,
            files: self.files,
            clock,
            from: side(self.from)?,
            to: side(self.to)?,
            mark: self.mark(),
        })
    }

    /// The move as data (MG-REQ-0192): what it copied, and where the former catalog is `kept`;
    /// `None` when nothing was moved.
    #[must_use]
    pub fn result(&self, copied: Copied, kept: Option<&[String]>) -> CatalogMove {
        let [from, to] = self.places();
        CatalogMove {
            from,
            to,
            copied: mergus_events_v1::Copied {
                tables: copied.tables,
                versions: copied.versions,
                files: copied.files,
                operations: copied.operations,
            },
            kept: kept.unwrap_or_default().to_vec(),
            moved: kept.is_some(),
        }
    }

    /// The names of the catalog the project had and of the new one.
    fn places(&self) -> [String; 2] {
        [self.from, self.to]
            .map(|configuration| self.shown(&configuration.warehouse(self.root).catalog.name()))
    }

    /// What is copied and where.
    #[must_use]
    pub fn lines(&self, copied: Copied) -> Vec<Text> {
        let [from, to] = self.places();
        vec![
            text!("upkeep-move-from-to", from, to),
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

/// Takes the mark of a copy off the catalog of the project at `root`, read as `configuration`, when
/// the move that made it stopped after `project.toml` named it: a move that begins again must not
/// take what the project wrote since for its own copy (MG-REQ-0535.3). `side` gives the side of
/// that catalog. Called before the project writes in it.
///
/// # Errors
///
/// Fails when the mark cannot be taken off, and as `side` does.
pub fn used<E: From<MoveError>>(
    (files, database): (&dyn FileSystem, Option<&dyn Database>),
    root: &Path,
    configuration: &Configuration,
    side: impl FnOnce() -> Result<Side, E>,
) -> Result<(), E> {
    let named_now = configuration.warehouse(root).catalog.name();
    let (Ok(name), Some(database)) = (files.read(&root.join(NAMING)), database) else {
        return Ok(());
    };
    // `project.toml` names the former one: the copy is not in use.
    if name != named_now.as_bytes() {
        return Ok(());
    }
    side()?.used(database, files)?;
    Ok(named(files, root)?)
}

/// Forgets which catalog was being named: it has no mark.
fn named(files: &dyn FileSystem, root: &Path) -> Result<(), MoveError> {
    match files.remove_file(&root.join(NAMING)) {
        Ok(()) | Err(PortError::NotFound(_)) => Ok(()),
        Err(error) => Err(failed(text!("upkeep-move-to-make"))(error)),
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

/// The project at `root` with the catalog that it had before the one of `configuration`, when the
/// move that changed it stopped before it renamed the former one (MG-REQ-0535.3).
#[must_use]
pub fn left_behind(
    files: &dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
) -> Option<Configuration> {
    let mut former = configuration.clone();
    let is_left = match configuration.warehouse(root).catalog {
        Catalog::Postgres { .. } => {
            set_catalog(&mut former, None);
            written(files, &former.warehouse(root).catalog)
        }
        Catalog::Sqlite { .. } => {
            let left = remembered(files, root).filter(|(_, renamed)| !renamed);
            let secret = left.map(|(secret, _)| secret);
            set_catalog(&mut former, secret.as_deref());
            secret.is_some()
        }
    };
    is_left.then_some(former)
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

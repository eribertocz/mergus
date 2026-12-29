//! The places of a copy: each place of `project.toml` outside the folder of the project replaced
//! by its directory in the copy, and the places the copy lacks (MG-REQ-1551.1, MG-REQ-1551.2,
//! MG-REQ-1551.6).

use std::path::{Path, PathBuf};

use mergus_contracts::{Diagnostic, Text, text};
use mergus_ports::FileSystem;
use mergus_project::{Configuration, plain};
use serde_json::{Map, Value};

use crate::UpkeepError;

/// The name of the place of the project directory (MG-REQ-1550).
pub const PROJECT: &str = "project";

/// The code of a missing place (MG-REQ-1551.4).
const MISSING: &str = "MG-1502";

/// A copy whose configuration names only paths of the copy.
pub(crate) struct Copy {
    /// The configuration, each place its directory in the copy.
    pub(crate) configuration: Configuration,
    /// The finding of each place that is not in the copy.
    pub(crate) missing: Vec<Diagnostic>,
}

/// The finding of the place `place` that is not in the copy, for `reason`.
fn missing(place: &str, reason: Text) -> Diagnostic {
    Diagnostic::of_code(MISSING, text!("upkeep-place-missing", place, reason))
}

/// The finding of a copy whose project directory lacks `project.toml`, at `manifest`: which
/// other places the copy needs is written in that file.
#[must_use]
pub fn missing_project(manifest: &Path) -> Diagnostic {
    missing(PROJECT, text!("upkeep-no-path", path = manifest.display()))
}

impl Copy {
    /// The copy in `directory` of the project of `configuration`: its folder is `project`, and
    /// each place that it has elsewhere is `warehouse`, `data` or `files`.
    ///
    /// # Errors
    ///
    /// Fails with [`UpkeepError::Unreadable`] when the file system cannot tell whether a place
    /// is there.
    pub(crate) fn of(
        files: &dyn FileSystem,
        directory: &Path,
        configuration: &Configuration,
    ) -> Result<Self, UpkeepError> {
        let mut walk = Walk {
            files,
            directory,
            root: directory.join(PROJECT),
            places: Vec::new(),
            missing: Vec::new(),
        };
        let mut configuration = configuration.clone();
        if let Value::Object(project) = &mut configuration.project.value {
            for (table, place) in [("warehouse", "warehouse"), ("files", "files")] {
                if let Some(table) = project.get_mut(table).and_then(Value::as_object_mut) {
                    walk.replace(table, ("location", place), place)?;
                }
            }
            if let Some(warehouse) = project.get_mut("warehouse").and_then(Value::as_object_mut) {
                walk.replace(warehouse, ("data", "warehouse"), "data")?;
                walk.catalog(warehouse, "warehouse");
            }
            let environments = project
                .get_mut("environments")
                .and_then(Value::as_object_mut);
            for (name, environment) in environments.into_iter().flatten() {
                let own = environment
                    .get_mut("warehouse")
                    .and_then(Value::as_object_mut);
                if let Some(warehouse) = own {
                    let table = format!("environments.{name}.warehouse");
                    walk.within(warehouse, "location", &table);
                    walk.within(warehouse, "data", &table);
                    walk.catalog(warehouse, &table);
                }
            }
        }
        Ok(Self {
            configuration,
            missing: walk.missing,
        })
    }
}

/// The replacement of the places of one configuration.
struct Walk<'a> {
    files: &'a dyn FileSystem,
    /// The directory of the copy.
    directory: &'a Path,
    /// The project in the copy, which stands for the folder a relative path starts at.
    root: PathBuf,
    /// The original path of each place, and its directory in the copy.
    places: Vec<(PathBuf, PathBuf)>,
    missing: Vec<Diagnostic>,
}

impl Walk<'_> {
    /// Replaces the path that `table`, named `named`, has at `key` by where the copy has it: in
    /// the project, inside a place already found, or in the directory `place` of the copy. A path
    /// the project does not set is in the project, and an optional place may not be there.
    fn replace(
        &mut self,
        table: &mut Map<String, Value>,
        (key, named): (&str, &str),
        place: &str,
    ) -> Result<(), UpkeepError> {
        let Some(original) = self.original(table, key, named) else {
            return Ok(());
        };
        if let Some(copied) = self.copied(&original) {
            table.insert(key.to_owned(), text(&copied));
            return Ok(());
        }
        let copied = self.directory.join(place);
        table.insert(key.to_owned(), text(&copied));
        let exists = self
            .files
            .exists(&copied)
            .map_err(|error| UpkeepError::Unreadable(error.text()))?;
        if !exists {
            let reason = text!("upkeep-no-path", path = copied.display());
            self.missing.push(missing(place, reason));
        }
        self.places.push((original, copied));
        Ok(())
    }

    /// Does the same for a path of the store of an environment, which is no place of its own: it
    /// is in the copy when it lies inside one.
    fn within(&mut self, table: &mut Map<String, Value>, key: &str, named: &str) {
        let Some(original) = self.original(table, key, named) else {
            return;
        };
        match self.copied(&original) {
            Some(copied) => {
                table.insert(key.to_owned(), text(&copied));
            }
            None => {
                let reason = text!("upkeep-place-outside", key = format!("{named}.{key}"));
                self.missing.push(missing("warehouse", reason));
            }
        }
    }

    /// Finds that the copy lacks the catalog of `table`, named `named`, when it is in PostgreSQL:
    /// its own backup keeps it.
    fn catalog(&mut self, table: &Map<String, Value>, named: &str) {
        let catalog = table.get("catalog").and_then(Value::as_str);
        if catalog.is_some_and(|catalog| catalog != "sqlite") {
            let reason = text!(
                "upkeep-catalog-in-postgres",
                key = format!("{named}.catalog")
            );
            self.missing.push(missing("warehouse", reason));
        }
    }

    /// The original path that `table`, named `named`, has at `key`; `None` when it has none, and,
    /// with the missing place, when it is no directory.
    fn original(&mut self, table: &Map<String, Value>, key: &str, named: &str) -> Option<PathBuf> {
        let given = table.get(key).and_then(Value::as_str)?;
        if given.contains("://") {
            let reason = text!("upkeep-not-directory", key = format!("{named}.{key}"));
            let place = if key == "data" {
                key
            } else {
                named.rsplit('.').next().unwrap_or(named)
            };
            self.missing.push(missing(place, reason));
            return None;
        }
        Some(plain(&self.root.join(given)))
    }

    /// Where the copy holds the original path `original`: in the innermost place it lies in.
    fn copied(&self, original: &Path) -> Option<PathBuf> {
        let project = (self.root.clone(), self.root.clone());
        self.places
            .iter()
            .chain(std::iter::once(&project))
            .filter_map(|(place, copied)| {
                let rest = original.strip_prefix(place).ok()?;
                Some((place.components().count(), copied.join(rest)))
            })
            .max_by_key(|(depth, _)| *depth)
            .map(|(_, path)| path)
    }
}

fn text(path: &Path) -> Value {
    Value::from(path.display().to_string())
}

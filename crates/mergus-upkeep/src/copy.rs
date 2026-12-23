//! The places of a copy: each location of `project.toml` replaced by its directory in the
//! copy, and the places the copy lacks (MG-REQ-1551.1, MG-REQ-1551.2, MG-REQ-1551.6).

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use mergus_contracts::Diagnostic;
use mergus_ports::FileSystem;
use mergus_project::{Configuration, PROD};
use serde_json::{Map, Value};

use crate::UpkeepError;

/// The name of the place of the project directory (MG-REQ-1550).
pub const PROJECT: &str = "project";

/// The zones that are places, by name, each set by its `location`.
const ZONES: [&str; 3] = ["raw", "gold", "ops"];

/// The keys of a zone that name a path inside its `location`, which they default to.
const PATHS: [&str; 2] = ["catalog", "data_path"];

/// The code of a missing place (MG-REQ-1551.4).
const MISSING: &str = "MG-1502";

/// A copy whose configuration names only paths of the copy.
pub(crate) struct Copy {
    /// The configuration, each location its directory in the copy.
    pub(crate) configuration: Configuration,
    /// The gold of each environment that has one in the copy.
    pub(crate) golds: BTreeMap<String, PathBuf>,
    /// The finding of each place that is not in the copy.
    pub(crate) missing: Vec<Diagnostic>,
}

/// The finding of the place `place` that is not in the copy, for `reason`.
fn missing(place: &str, reason: &str) -> Diagnostic {
    Diagnostic::of_code(
        MISSING,
        format!("the place `{place}` is missing from the copy: {reason}"),
    )
}

/// The finding of a copy whose project directory lacks `project.toml`, at `manifest`: which
/// other places the copy needs is written in that file.
#[must_use]
pub fn missing_project(manifest: &Path) -> Diagnostic {
    missing(PROJECT, &format!("`{}` does not exist", manifest.display()))
}

impl Copy {
    /// The copy in `directory` of the project of `configuration`.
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
        let mut golds = BTreeMap::new();
        if let Value::Object(project) = &mut configuration.project.value {
            for zone in ZONES {
                if let Some(location) = walk.zone(project, zone)?
                    && zone == "gold"
                {
                    golds.insert(PROD.to_owned(), location);
                }
            }
            let environments = project
                .get_mut("environments")
                .and_then(Value::as_object_mut);
            for (name, environment) in environments.into_iter().flatten() {
                let Some(environment) = environment.as_object_mut() else {
                    continue;
                };
                if environment.contains_key("gold") {
                    golds.remove(name);
                }
                if let Some(location) = walk.environment_gold(name, environment)? {
                    golds.insert(name.clone(), location);
                }
            }
        }
        Ok(Self {
            configuration,
            golds,
            missing: walk.missing,
        })
    }
}

/// The replacement of the locations of one configuration.
struct Walk<'a> {
    files: &'a dyn FileSystem,
    /// The directory of the copy.
    directory: &'a Path,
    /// The project in the copy, which stands for the directory a relative path starts at.
    root: PathBuf,
    /// The original path of each place, and its directory in the copy.
    places: Vec<(PathBuf, PathBuf)>,
    missing: Vec<Diagnostic>,
}

impl Walk<'_> {
    /// Replaces the paths of the zone `name` of `project` by those of its place, and returns
    /// the directory of the place when the copy holds it. A zone the project does not set is
    /// not needed.
    fn zone(
        &mut self,
        project: &mut Map<String, Value>,
        name: &str,
    ) -> Result<Option<PathBuf>, UpkeepError> {
        let Some(zone) = project.get_mut(name).and_then(Value::as_object_mut) else {
            return Ok(None);
        };
        let Some(original) = self.directory_of(zone, name, name) else {
            return Ok(None);
        };
        let place = self.directory.join(name);
        self.places.push((original.clone(), place.clone()));
        self.paths(zone, name, (&original, &place), name);
        zone.insert("location".to_owned(), text(&place));
        let exists = self
            .files
            .exists(&place)
            .map_err(|error| UpkeepError::Unreadable(error.to_string()))?;
        if !exists {
            let reason = format!("`{}` does not exist", place.display());
            self.missing.push(missing(name, &reason));
            return Ok(None);
        }
        Ok(Some(place))
    }

    /// Does the same for the gold of the environment `name`, which is no place of its own: it
    /// is in the copy when it lies inside one.
    fn environment_gold(
        &mut self,
        name: &str,
        environment: &mut Map<String, Value>,
    ) -> Result<Option<PathBuf>, UpkeepError> {
        let Some(zone) = environment.get_mut("gold").and_then(Value::as_object_mut) else {
            return Ok(None);
        };
        let key = format!("environments.{name}.gold");
        let Some(original) = self.directory_of(zone, "gold", &key) else {
            return Ok(None);
        };
        let Some(copied) = self.copied(&original) else {
            let reason = format!("`{key}.location` names a path outside every place");
            self.missing.push(missing("gold", &reason));
            return Ok(None);
        };
        self.paths(zone, "gold", (&original, &copied), &key);
        zone.insert("location".to_owned(), text(&copied));
        Ok(Some(copied))
    }

    /// The original directory of `zone`, at the key `key`; `None`, with the missing place
    /// `place`, for a `cloud` zone, whose location is no directory (MG-REQ-1550.3).
    fn directory_of(
        &mut self,
        zone: &Map<String, Value>,
        place: &str,
        key: &str,
    ) -> Option<PathBuf> {
        let location = zone.get("location").and_then(Value::as_str)?;
        if zone.get("profile").and_then(Value::as_str) == Some("cloud") {
            let reason = format!("`{key}.location` is not a directory");
            self.missing.push(missing(place, &reason));
            return None;
        }
        Some(plain(&self.root.join(location)))
    }

    /// Replaces each path `zone` sets inside `original` by its path inside `copied`; one
    /// outside is the missing place `place`, and its default is read instead.
    fn paths(
        &mut self,
        zone: &mut Map<String, Value>,
        place: &str,
        (original, copied): (&Path, &Path),
        key: &str,
    ) {
        for path in PATHS {
            let Some(given) = zone.get(path).and_then(Value::as_str) else {
                continue;
            };
            let full = plain(&self.root.join(given));
            match full.strip_prefix(original) {
                Ok(rest) => {
                    let inside = text(&copied.join(rest));
                    zone.insert(path.to_owned(), inside);
                }
                Err(_) => {
                    let reason = format!("`{key}.{path}` names a path outside `{key}.location`");
                    self.missing.push(missing(place, &reason));
                    zone.remove(path);
                }
            }
        }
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

/// `path` without its `.` and `..` parts.
#[must_use]
pub fn plain(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                plain.pop();
            }
            part => plain.push(part),
        }
    }
    plain
}

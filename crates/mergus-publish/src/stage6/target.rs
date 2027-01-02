//! What a publishing run needs, checked before anything is executed (MG-REQ-0719.4 to .6):
//! a store it can write, at least one gold model and the project's Ossie model, when it has one
//! (MG-REQ-0751).

use mergus_contracts::{Text, Told, displayed, text};
use std::path::{Path, PathBuf};

use super::Stores;
use mergus_contracts::names::MENURA_PROGRAM;
use mergus_ports::{FileSystem, PortError};
use mergus_project::{Configuration, Model, ReadProject, Warehouse};

/// The code of a publishing run whose project has a semantic model half set up: files under
/// `ossie/` and no valid `code/ossie/latest` (MG-REQ-0719.4, MG-REQ-0751.3).
pub const NO_OSSIE_MODEL: &str = "MG-0710";

/// The code of a run whose data is in an object store, which this version does not write
/// (MG-REQ-0719.6).
pub const OBJECT_STORE: &str = "MG-0711";

/// The folder of the Ossie models, relative to the project root (MG-REQ-0231).
const OSSIE: &str = "code/ossie";

/// The file under [`OSSIE`] that names the current model.
const LATEST: &str = "latest";

/// Where a run publishes: the store and the Ossie model given to Menura.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishTarget {
    /// The store of the environment.
    pub warehouse: Warehouse,
    /// That store and the one of `prod`, ready to be attached.
    pub stores: Stores,
    /// The Ossie model file that `code/ossie/latest` names; `None` for a project without metrics,
    /// which publishes without Menura (MG-REQ-0751).
    pub model: Option<PathBuf>,
    /// The Menura that checks the model: `menura` on `PATH`, until the command that publishes
    /// found the one to use (MG-REQ-0221).
    pub menura: String,
}

/// Why a run that would publish cannot start (MG-REQ-0719.4, MG-REQ-0719.6).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TargetError {
    /// The project has files under `ossie/` and no `code/ossie/latest`, or it names no file.
    NoOssieModel {
        /// What is missing.
        reason: Text,
    },
    /// The data of the store is in an object store.
    ObjectStore {
        /// The place `project.toml` names.
        data: String,
    },
    /// The files of the project cannot be read.
    Port(#[from] PortError),
}

impl TargetError {
    /// The `MG-####` code of the error, that of its port error when a port failed, `None` when
    /// it has none (MG-REQ-0153).
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::NoOssieModel { .. } => Some(NO_OSSIE_MODEL),
            Self::ObjectStore { .. } => Some(OBJECT_STORE),
            Self::Port(error) => error.code(),
        }
    }
}

impl Told for TargetError {
    fn text(&self) -> Text {
        match self {
            Self::NoOssieModel { reason } => text!("publish-no-ossie-model", reason),
            Self::ObjectStore { data } => text!("publish-object-store", data),
            Self::Port(error) => text!("publish-target-port", error = error.text::<Text, _>()),
        }
    }
}

displayed!(TargetError);

/// Where the run of `read`, which uses `stores`, publishes, or `None` when stage 6 is skipped: the project
/// has no gold model (MG-REQ-0719.5).
///
/// # Errors
///
/// Fails with [`TargetError::ObjectStore`] when the data is in an object store, with
/// [`TargetError::NoOssieModel`] when `code/ossie/latest` is missing, empty or names no file, and
/// with [`TargetError::Port`] when it cannot be read.
pub fn publication_target(
    files: &dyn FileSystem,
    read: &ReadProject,
    stores: Stores,
) -> Result<Option<PublishTarget>, TargetError> {
    let has_gold_model = read
        .layout
        .models
        .iter()
        .any(|model| Model::is_published(&model.name));
    if !has_gold_model {
        return Ok(None);
    }
    let warehouse = writable(&read.configuration, &read.root)?;
    let model = semantic_model(files, &read.root)?;
    Ok(Some(PublishTarget {
        warehouse,
        stores,
        model,
        menura: MENURA_PROGRAM.to_owned(),
    }))
}

/// The store of the project at `root` with `configuration`, whose data this version can write.
///
/// # Errors
///
/// Fails with [`TargetError::ObjectStore`] when its data is in an object store.
pub fn writable(configuration: &Configuration, root: &Path) -> Result<Warehouse, TargetError> {
    let warehouse = configuration.warehouse(root);
    if warehouse.in_object_store() {
        return Err(TargetError::ObjectStore {
            data: warehouse.data.display().to_string(),
        });
    }
    Ok(warehouse)
}

/// The Ossie model of the project at `root`: the file that `code/ossie/latest` names, or `None` when
/// `ossie/` is absent or empty and the project has no metrics (MG-REQ-0751).
///
/// # Errors
///
/// Fails with [`TargetError::NoOssieModel`] when `ossie/` holds something and `code/ossie/latest` is
/// missing, empty or names no file, and with [`TargetError::Port`] when it cannot be read.
pub fn semantic_model(files: &dyn FileSystem, root: &Path) -> Result<Option<PathBuf>, TargetError> {
    let folder = root.join(OSSIE);
    let entries = match files.list_dir(&folder) {
        Err(PortError::NotFound(_)) => return Ok(None),
        entries => entries?,
    };
    if entries.is_empty() {
        return Ok(None);
    }
    ossie_model(files, root).map(Some)
}

/// The file under `<root>/ossie/` that `code/ossie/latest` names: its text, surrounding whitespace
/// ignored (MG-REQ-0719.4).
fn ossie_model(files: &dyn FileSystem, root: &Path) -> Result<PathBuf, TargetError> {
    let folder = root.join(OSSIE);
    let latest = folder.join(LATEST);
    let missing = |reason: Text| TargetError::NoOssieModel { reason };
    if !files.exists(&latest)? {
        return Err(missing(text!("publish-ossie-missing")));
    }
    let text = String::from_utf8(files.read(&latest)?)
        .map_err(|_| missing(text!("publish-ossie-not-utf8")))?;
    let name = text.trim();
    if name.is_empty() || name.contains(['/', '\\', '\n']) || name == LATEST {
        return Err(missing(text!("publish-ossie-names-none")));
    }
    let model = folder.join(name);
    if !files.exists(&model)? {
        return Err(TargetError::NoOssieModel {
            reason: text!("publish-ossie-names-missing", name),
        });
    }
    Ok(model)
}

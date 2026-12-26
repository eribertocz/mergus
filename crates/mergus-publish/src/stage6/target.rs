//! What a publishing run needs, checked before anything is executed (MG-REQ-0719.4 to .6):
//! the gold zone, at least one gold model and the project's Ossie model, when it has one
//! (MG-REQ-0751).

use std::path::{Path, PathBuf};

use mergus_adapter_ducklake::{Profile, Zone, ZoneStorage, zone_storage};
use mergus_contracts::names::MENURA_PROGRAM;
use mergus_ports::{FileSystem, PortError};
use mergus_project::ReadProject;

/// The code of a publishing run whose project has a semantic model half set up: files under
/// `ossie/` and no valid `ossie/latest` (MG-REQ-0719.4, MG-REQ-0751.3).
pub const NO_OSSIE_MODEL: &str = "MG-0710";

/// The code of a publishing run whose gold is `cloud` (MG-REQ-0719.6).
pub const CLOUD_GOLD: &str = "MG-0711";

/// The folder of the Ossie models, relative to the project root (MG-REQ-0231).
const OSSIE: &str = "ossie";

/// The file under [`OSSIE`] that names the current model.
const LATEST: &str = "latest";

/// Where a run publishes: the gold zone and the Ossie model given to Menura.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishTarget {
    /// The storage of `[gold]`, of profile `local` or `shared`.
    pub gold: ZoneStorage,
    /// The Ossie model file that `ossie/latest` names; `None` for a project without metrics,
    /// which publishes without Menura (MG-REQ-0751).
    pub model: Option<PathBuf>,
    /// The Menura that checks the model: `menura` on `PATH`, until the command that publishes
    /// found the one to use (MG-REQ-0221).
    pub menura: String,
    /// Whether `[gold]` sets `encrypted = true`, so that the gold catalog is attached
    /// encrypted (MG-REQ-1053.1).
    pub encrypted: bool,
}

/// Why a run that would publish cannot start (MG-REQ-0719.4, MG-REQ-0719.6).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TargetError {
    /// The project has files under `ossie/` and no `ossie/latest`, or it names no file.
    #[error(
        "the run would publish and the semantic model of the project is half set up: {reason}; \
         nothing was executed"
    )]
    NoOssieModel {
        /// What is missing.
        reason: String,
    },
    /// `[gold]` is of profile `cloud`.
    #[error(
        "the run would publish to a `cloud` gold, and this release does not publish to it; \
         nothing was executed"
    )]
    CloudGold,
    /// The files of the project cannot be read.
    #[error("the Ossie model cannot be read: {0}")]
    Port(#[from] PortError),
}

impl TargetError {
    /// The `MG-####` code of the error, that of its port error when a port failed, `None` when
    /// it has none (MG-REQ-0153).
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::NoOssieModel { .. } => Some(NO_OSSIE_MODEL),
            Self::CloudGold => Some(CLOUD_GOLD),
            Self::Port(error) => error.code(),
        }
    }
}

/// Where the run of `read` publishes, or `None` when stage 6 is skipped: the project declares
/// no `[gold]` or has no gold model (MG-REQ-0719.5).
///
/// # Errors
///
/// Fails with [`TargetError::CloudGold`] for a `cloud` gold, with
/// [`TargetError::NoOssieModel`] when `ossie/latest` is missing, empty or names no file, and
/// with [`TargetError::Port`] when it cannot be read.
pub fn publication_target(
    files: &dyn FileSystem,
    read: &ReadProject,
) -> Result<Option<PublishTarget>, TargetError> {
    let gold = zone_storage(&read.configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold);
    let has_gold_model = read
        .layout
        .models
        .iter()
        .any(|model| model.published_name().is_some());
    let Some(gold) = gold.filter(|_| has_gold_model) else {
        return Ok(None);
    };
    if gold.profile == Profile::Cloud {
        return Err(TargetError::CloudGold);
    }
    let model = semantic_model(files, &read.root)?;
    Ok(Some(PublishTarget {
        gold,
        model,
        menura: MENURA_PROGRAM.to_owned(),
        encrypted: read.configuration.gold_encrypted(),
    }))
}

/// The Ossie model of the project at `root`: the file that `ossie/latest` names, or `None` when
/// `ossie/` is absent or empty and the project has no metrics (MG-REQ-0751).
///
/// # Errors
///
/// Fails with [`TargetError::NoOssieModel`] when `ossie/` holds something and `ossie/latest` is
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

/// The file under `<root>/ossie/` that `ossie/latest` names: its text, surrounding whitespace
/// ignored (MG-REQ-0719.4).
fn ossie_model(files: &dyn FileSystem, root: &Path) -> Result<PathBuf, TargetError> {
    let folder = root.join(OSSIE);
    let latest = folder.join(LATEST);
    let missing = |reason: &str| TargetError::NoOssieModel {
        reason: reason.to_owned(),
    };
    if !files.exists(&latest)? {
        return Err(missing("`ossie/latest` does not exist"));
    }
    let text = String::from_utf8(files.read(&latest)?)
        .map_err(|_| missing("`ossie/latest` is not UTF-8"))?;
    let name = text.trim();
    if name.is_empty() || name.contains(['/', '\\', '\n']) || name == LATEST {
        return Err(missing("`ossie/latest` names no file of `ossie/`"));
    }
    let model = folder.join(name);
    if !files.exists(&model)? {
        return Err(TargetError::NoOssieModel {
            reason: format!("`ossie/latest` names `ossie/{name}`, which does not exist"),
        });
    }
    Ok(model)
}

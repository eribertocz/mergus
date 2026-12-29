//! Why the upkeep of a project stops.

use mergus_contracts::{Text, Told, displayed, text};
use std::path::Path;

use mergus_catalog::CatalogError;

/// Why the upkeep of a project stops.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UpkeepError {
    /// State of another state version than the binary: nothing is written to it
    /// (MG-REQ-1546.2).
    Version {
        /// The state found.
        path: String,
        /// Its state version, `0` when it has none.
        found: u32,
        /// The state version of the binary.
        binary: u32,
    },
    /// A file or directory of the project cannot be read.
    Unreadable(Text),
    /// A file cannot be written.
    Unwritable {
        /// Its path.
        path: String,
        /// What the file system said.
        message: Text,
    },
}

impl UpkeepError {
    /// The `MG-####` code of the error.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Version { found, binary, .. } if found > binary => "MG-1501",
            Self::Version { .. } => "MG-1504",
            Self::Unreadable(_) => "MG-1303",
            Self::Unwritable { .. } => "MG-1308",
        }
    }

    /// The file or directory `path` cannot be read.
    pub(crate) fn unreadable(path: &Path, error: Text) -> Self {
        Self::Unreadable(text!("upkeep-at", path = path.display(), error))
    }

    /// The file or directory `path` cannot be written.
    pub(crate) fn unwritable(path: &Path, message: Text) -> Self {
        Self::Unwritable {
            path: path.display().to_string(),
            message,
        }
    }
}

impl From<&CatalogError> for UpkeepError {
    fn from(error: &CatalogError) -> Self {
        match error {
            CatalogError::StateVersion { key, found, binary } => Self::Version {
                path: key.clone(),
                found: *found,
                binary: *binary,
            },
            error => Self::Unreadable(error.text()),
        }
    }
}

impl Told for UpkeepError {
    fn text(&self) -> Text {
        match self {
            Self::Version {
                path,
                found,
                binary,
            } if found > binary => text!("upkeep-newer", path, found, binary),
            Self::Version {
                path,
                found,
                binary,
            } => text!("upkeep-older", path, found, binary),
            Self::Unreadable(detail) => text!("upkeep-unreadable", detail),
            Self::Unwritable { path, message } => text!("upkeep-unwritable", path, message),
        }
    }
}

displayed!(UpkeepError);

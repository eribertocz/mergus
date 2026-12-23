//! Why the upkeep of a project stops.

use std::cmp::Ordering;
use std::fmt::Display;
use std::path::Path;

use mergus_catalog::CatalogError;
use mergus_ops::migrations::compare;
use mergus_ops::tables::CONTRACT_VERSION;

/// Why the upkeep of a project stops.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UpkeepError {
    /// State of an older state version than the binary: nothing is written to it
    /// (MG-REQ-1541.2).
    #[error(
        "`{path}` holds state of {found}, older than {binary} of this binary; run `mergus migrate` first"
    )]
    Older {
        /// The state found.
        path: String,
        /// Its version, such as `state version 0`.
        found: String,
        /// The version of the binary.
        binary: String,
    },
    /// State of a newer state version than the binary (MG-REQ-1541.3).
    #[error(
        "`{path}` holds state of {found}, newer than {binary} of this binary; use a newer binary"
    )]
    Newer {
        /// The state found.
        path: String,
        /// Its version, such as `state version 2`.
        found: String,
        /// The version of the binary.
        binary: String,
    },
    /// A file or directory of the project cannot be read.
    #[error("the project cannot be read: {0}")]
    Unreadable(String),
    /// A file cannot be written.
    #[error("`{path}` cannot be written: {message}")]
    Unwritable {
        /// Its path.
        path: String,
        /// What the file system said.
        message: String,
    },
}

impl UpkeepError {
    /// The `MG-####` code of the error.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Newer { .. } => "MG-1501",
            Self::Older { .. } => "MG-1504",
            Self::Unreadable(_) => "MG-1303",
            Self::Unwritable { .. } => "MG-1308",
        }
    }

    /// The file or directory `path` cannot be read.
    pub(crate) fn unreadable(path: &Path, error: &impl Display) -> Self {
        Self::Unreadable(format!("`{}`: {error}", path.display()))
    }

    /// The file or directory `path` cannot be written.
    pub(crate) fn unwritable(path: &Path, error: &impl Display) -> Self {
        Self::Unwritable {
            path: path.display().to_string(),
            message: error.to_string(),
        }
    }

    /// The ops database `database` is of the `mergus_ops` version `found`, when that is newer
    /// than the one of the binary.
    pub(crate) fn newer_ops(database: &Path, found: &str) -> Option<Self> {
        (compare(found, CONTRACT_VERSION) == Some(Ordering::Greater)).then(|| Self::Newer {
            path: database.display().to_string(),
            found: format!("mergus_ops {found}"),
            binary: format!("mergus_ops {CONTRACT_VERSION}"),
        })
    }
}

impl From<&CatalogError> for UpkeepError {
    fn from(error: &CatalogError) -> Self {
        let CatalogError::StateVersion { key, found, binary } = error else {
            return Self::Unreadable(error.to_string());
        };
        let path = key.clone();
        let newer = found > binary;
        let found = format!("state version {found}");
        let binary = format!("state version {binary}");
        if newer {
            Self::Newer {
                path,
                found,
                binary,
            }
        } else {
            Self::Older {
                path,
                found,
                binary,
            }
        }
    }
}

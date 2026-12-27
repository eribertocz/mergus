//! Why the upkeep of a project stops.

use std::cmp::Ordering;
use std::fmt::Display;
use std::path::Path;

use mergus_catalog::CatalogError;
use mergus_contracts::Text;
use mergus_ops::migrations::compare;
use mergus_ops::tables::CONTRACT_VERSION;

/// Why the upkeep of a project stops.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UpkeepError {
    /// State of an older state version than the binary: nothing is written to it
    /// (MG-REQ-1541.2).
    Older {
        /// The state found.
        path: String,
        /// Its version, such as `state version 0`.
        found: Text,
        /// The version of the binary.
        binary: Text,
    },
    /// State of a newer state version than the binary (MG-REQ-1541.3).
    Newer {
        /// The state found.
        path: String,
        /// Its version, such as `state version 2`.
        found: Text,
        /// The version of the binary.
        binary: Text,
    },
    /// A file or directory of the project cannot be read.
    Unreadable(String),
    /// A file cannot be written.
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
            found: ops_version(found),
            binary: ops_version(CONTRACT_VERSION),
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
        let found = state_version(found.to_string());
        let binary = state_version(binary.to_string());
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

impl UpkeepError {
    /// What happened, for a person.
    #[must_use]
    pub fn text(&self) -> mergus_contracts::Text {
        match self {
            Self::Older {
                path,
                found,
                binary,
            } => Text::new("upkeep-older")
                .with("path", path)
                .with("found", found.clone())
                .with("binary", binary.clone()),
            Self::Newer {
                path,
                found,
                binary,
            } => Text::new("upkeep-newer")
                .with("path", path)
                .with("found", found.clone())
                .with("binary", binary.clone()),
            Self::Unreadable(detail) => Text::new("upkeep-unreadable").with("detail", detail),
            Self::Unwritable { path, message } => Text::new("upkeep-unwritable")
                .with("path", path)
                .with("message", message),
        }
    }
}

/// English, for logs and records (MG-REQ-1320.2).
impl std::fmt::Display for UpkeepError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.text().render(mergus_contracts::Language::English))
    }
}

/// The version of the state files, as a message names it.
fn state_version(version: String) -> Text {
    Text::new("upkeep-state-version").with("version", version)
}

/// The version of the ops database, as a message names it.
fn ops_version(version: &str) -> Text {
    Text::new("upkeep-ops-version").with("version", version)
}

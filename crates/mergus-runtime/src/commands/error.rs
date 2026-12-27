//! The errors of the binary itself, each with its `MG-13xx` code, or the `MG-07xx` code of
//! `run` and `backfill` (MG-REQ-0008).

use crate::commands::name::PRODUCT;
use mergus_command::UsageError;
use mergus_cycle::CycleError;
use mergus_upkeep::UpkeepError;

/// A failure of the binary, outside the checks of the crates it calls.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CommandError {
    /// The command line is not one a command takes (MG-REQ-0297).
    #[error(transparent)]
    Usage(#[from] UsageError),
    /// A name given to `init`, `new model` or `add source` is not a lowercase identifier
    /// (MG-REQ-0305, MG-REQ-1350.3).
    #[error("{kind} name `{name}` is not a lowercase identifier; use `{suggestion}`")]
    InvalidName {
        /// What the name names: `project`, `model`, `schema` or `source`.
        kind: &'static str,
        /// The name given.
        name: String,
        /// The valid name of MG-REQ-0360.
        suggestion: String,
    },
    /// The name of a new model is the name of another model (MG-REQ-0303, MG-REQ-1350.3).
    #[error("model name `{name}` is taken by `{path}`")]
    NameTaken {
        /// The name given.
        name: String,
        /// The path of the model that has it, relative to the project root.
        path: String,
    },
    /// A file the command creates already exists (MG-REQ-1349.2, MG-REQ-1350.3).
    #[error("`{path}` already exists")]
    FileExists {
        /// The path of the file, relative to the folder the command writes in.
        path: String,
    },
    /// A file or a folder cannot be written.
    #[error("`{path}` cannot be written: {message}")]
    Unwritable {
        /// The path, relative to the folder the command writes in.
        path: String,
        /// What the file system said.
        message: String,
    },
    /// No directory from the current one upwards holds `project.toml` (MG-REQ-1344).
    #[error("no `project.toml` in `{start}` or in any directory above it")]
    ProjectNotFound {
        /// The directory the search started in.
        start: String,
    },
    /// The path of `--project-file` is not an existing file named `project.toml`
    /// (MG-REQ-1354.2).
    #[error("`{given}` of `--project-file` is not an existing file named `project.toml`")]
    NotAProjectFile {
        /// The path given.
        given: String,
    },
    /// `explain` names a code the catalog does not have (MG-REQ-1352.3).
    #[error("error code `{given}` does not exist{}", closest_suffix(.closest.as_deref()))]
    UnknownCode {
        /// The code given.
        given: String,
        /// The closest code of the catalog (MG-REQ-0359).
        closest: Option<&'static str>,
    },
    /// A setting has a value it does not allow (MG-REQ-1351).
    #[error("{origin} sets `max_parallel` to `{given}`, which is not an integer from 1")]
    InvalidSetting {
        /// Where the value comes from.
        origin: String,
        /// The value given.
        given: String,
    },
    /// The user configuration file is not TOML or has an unknown key (MG-REQ-1351).
    #[error("`{path}` is not valid: {message}")]
    InvalidUserConfig {
        /// The path of the file.
        path: String,
        /// What is wrong.
        message: String,
    },
    /// An idempotency key is given again, within its 24 hours, with other arguments
    /// (MG-REQ-1313).
    #[error("idempotency key `{key}` was used with other arguments")]
    IdempotencyConflict {
        /// The key given.
        key: String,
    },
    /// An idempotency key is claimed by a call still running (MG-REQ-1313.2).
    #[error("idempotency key `{key}` is claimed by a call still running")]
    IdempotencyClaimed {
        /// The key given.
        key: String,
    },
    /// Another program listens on the port given to `ui` (MG-REQ-1430.1).
    #[error("another program uses the port {port}")]
    PortInUse {
        /// The port.
        port: u16,
    },
    /// The program was built without the pieces that `ui --manifest` prints (MG-REQ-1440).
    #[error("this program holds no pieces of the interface, so `ui --manifest` has none to print")]
    NoPieces,
    /// `--from` or `--to` of `backfill` is not a date (MG-REQ-0710, MG-REQ-0657).
    #[error("`{option}` is `{given}`, which is not a date `YYYY-MM-DD`")]
    InvalidDate {
        /// The option.
        option: &'static str,
        /// The value given.
        given: String,
    },
    /// The range of `backfill` ends before it starts (MG-REQ-0657.1).
    #[error("the backfill ends at `{to}`, before it starts at `{from}`")]
    InvertedBackfill {
        /// `--from`.
        from: String,
        /// `--to`.
        to: String,
    },
    /// The run cycle cannot work.
    #[error(transparent)]
    Cycle(#[from] CycleError),
    /// The upkeep of the project stopped: its state is of another version (MG-REQ-1541), or a
    /// file of it cannot be read or written.
    #[error(transparent)]
    Upkeep(#[from] mergus_upkeep::UpkeepError),
    /// The Python of the Polars steps cannot be used (MG-REQ-0681.5, MG-REQ-0682).
    #[error(transparent)]
    Python(#[from] crate::commands::python::PythonError),
    /// A file or directory of the project cannot be read.
    #[error("the project cannot be read: {0}")]
    Unreadable(String),
    /// A port failed with a failure that has a code, such as that of its kind (MG-REQ-0153).
    #[error(transparent)]
    Port(mergus_ports::PortError),
    /// A defect of Mergus itself.
    #[error("internal error: {0}")]
    Internal(String),
}

impl CommandError {
    /// Returns the `MG-####` code of the error.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_runtime::CommandError;
    ///
    /// assert_eq!(CommandError::Internal("the socket closed".to_owned()).code(), "MG-1304");
    /// ```
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Usage(error) => error.code(),
            Self::ProjectNotFound { .. } => "MG-1302",
            Self::Unreadable(_) => "MG-1303",
            Self::Port(error) => error.code().unwrap_or("MG-1304"),
            Self::Internal(_) => "MG-1304",
            Self::InvalidName { .. } => "MG-1305",
            Self::NameTaken { .. } => "MG-1306",
            Self::FileExists { .. } => "MG-1307",
            Self::Unwritable { .. } => "MG-1308",
            Self::UnknownCode { .. } => "MG-1311",
            Self::InvalidSetting { .. } => "MG-1312",
            Self::InvalidUserConfig { .. } => "MG-1313",
            Self::IdempotencyConflict { .. } => "MG-1314",
            Self::IdempotencyClaimed { .. } => "MG-1315",
            Self::NotAProjectFile { .. } => "MG-1320",
            Self::PortInUse { .. } => "MG-1401",
            // The words are not ones this program takes.
            Self::NoPieces => "MG-1301",
            Self::InvalidDate { .. } | Self::InvertedBackfill { .. } => "MG-0706",
            Self::Cycle(error) => error.code(),
            Self::Upkeep(error) => error.code(),
            Self::Python(error) => error.code(),
        }
    }

    /// Returns the hint of the error when it is more precise than the catalog's: for an
    /// invalid command line, the valid word to use (MG-REQ-0297).
    pub(crate) fn hint(&self) -> Option<String> {
        match self {
            Self::Usage(error) => Some(error.hint().to_string()),
            Self::InvalidName { suggestion, .. } => Some(format!("Use `{suggestion}`.")),
            Self::Cycle(error) => error.hint(),
            Self::NoPieces => {
                Some("Use a released program, or build it after `just ui`.".to_owned())
            }
            Self::UnknownCode {
                closest: Some(closest),
                ..
            } => Some(format!("Use `{closest}`.")),
            Self::ProjectNotFound { .. }
            | Self::NotAProjectFile { .. }
            | Self::Unreadable(_)
            | Self::Port(_)
            | Self::Internal(_)
            | Self::NameTaken { .. }
            | Self::FileExists { .. }
            | Self::Unwritable { .. }
            | Self::UnknownCode { closest: None, .. }
            | Self::InvalidSetting { .. }
            | Self::InvalidUserConfig { .. }
            | Self::IdempotencyConflict { .. }
            | Self::IdempotencyClaimed { .. }
            | Self::PortInUse { .. }
            | Self::InvalidDate { .. }
            | Self::InvertedBackfill { .. }
            | Self::Upkeep(_)
            | Self::Python(_) => None,
        }
    }

    /// Returns the invocations that address the error (MG-REQ-1334).
    pub(crate) fn next(&self) -> Vec<Vec<String>> {
        match self {
            Self::ProjectNotFound { .. } => {
                vec![vec![PRODUCT.to_owned(), "init".to_owned()]]
            }
            Self::Upkeep(UpkeepError::Older { .. }) => {
                vec![vec![PRODUCT.to_owned(), "migrate".to_owned()]]
            }
            _ => Vec::new(),
        }
    }
}

/// `; did you mean` and the closest name in backquotes when one exists, otherwise nothing.
fn closest_suffix(closest: Option<&str>) -> String {
    closest.map_or_else(String::new, |closest| {
        format!("; did you mean `{closest}`?")
    })
}

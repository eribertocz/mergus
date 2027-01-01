//! The errors of the binary itself, each with its `MG-13xx` code, or the `MG-07xx` code of
//! `run` and `backfill` (MG-REQ-0008).

use crate::commands::name::PRODUCT;
use mergus_command::UsageError;
use mergus_command::settings::SettingError;
use mergus_contracts::{Diagnostic, Text, Told, displayed, text};
use mergus_cycle::CycleError;

/// A failure of the binary, outside the checks of the crates it calls.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CommandError {
    /// The command line is not one a command takes (MG-REQ-0297).
    Usage(#[from] UsageError),
    /// A name given to `init`, `new model` or `add source` is not a lowercase identifier
    /// (MG-REQ-0305, MG-REQ-1350.3).
    InvalidName {
        /// What the name names: `project`, `model`, `schema` or `source`.
        kind: &'static str,
        /// The name given.
        name: String,
        /// The valid name of MG-REQ-0360.
        suggestion: String,
    },
    /// The name of a new model is the name of another model (MG-REQ-0387, MG-REQ-1350.3).
    NameTaken {
        /// The name given.
        name: String,
        /// The path of the model that has it, relative to the project root.
        path: String,
    },
    /// A file the command creates already exists (MG-REQ-1349.2, MG-REQ-1350.3).
    FileExists {
        /// The path of the file, relative to the folder the command writes in.
        path: String,
    },
    /// A file or a folder cannot be written.
    Unwritable {
        /// The path, relative to the folder the command writes in.
        path: String,
        /// What the file system said.
        message: Text,
    },
    /// No directory from the current one upwards holds `project.toml` (MG-REQ-1344).
    ProjectNotFound {
        /// The directory the search started in.
        start: String,
    },
    /// The path of `--project` is not an existing file named `project.toml`
    /// (MG-REQ-1354.2).
    NotAProject {
        /// The path given.
        given: String,
    },
    /// `explain` names a code the catalog does not have (MG-REQ-1352.3).
    UnknownCode {
        /// The code given.
        given: String,
        /// The closest code of the catalog (MG-REQ-0359).
        closest: Option<&'static str>,
    },
    /// A setting has a value it does not allow (MG-REQ-1351).
    InvalidSetting {
        /// Where the value comes from.
        origin: Text,
        /// The value given.
        given: String,
    },
    /// The user configuration file is not TOML or has an unknown key (MG-REQ-1351).
    InvalidUserConfig {
        /// The path of the file.
        path: String,
        /// What is wrong.
        message: Text,
    },
    /// An idempotency key is given again, within its 24 hours, with other arguments
    /// (MG-REQ-1313).
    IdempotencyConflict {
        /// The key given.
        key: String,
    },
    /// An idempotency key is claimed by a call still running (MG-REQ-1313.2).
    IdempotencyClaimed {
        /// The key given.
        key: String,
    },
    /// Another program listens on the port given to `ui` (MG-REQ-1430.1).
    PortInUse {
        /// The port.
        port: u16,
    },
    /// The program was built without the pieces that `ui --manifest` prints (MG-REQ-1440).
    NoPieces,
    /// `--from` or `--to` of `backfill` is not a date (MG-REQ-0710, MG-REQ-0657).
    InvalidDate {
        /// The option.
        option: &'static str,
        /// The value given.
        given: String,
    },
    /// The range of `backfill` ends before it starts (MG-REQ-0657.1).
    InvertedBackfill {
        /// `--from`.
        from: String,
        /// `--to`.
        to: String,
    },
    /// The run cycle cannot work.
    Cycle(#[from] CycleError),
    /// The upkeep of the project stopped: its state is of another version (MG-REQ-1541), or a
    /// file of it cannot be read or written.
    Upkeep(#[from] mergus_upkeep::UpkeepError),
    /// A part of the project is where it cannot be (MG-REQ-0538.4).
    Misplaced(Box<Diagnostic>),
    /// The Python of the Polars steps cannot be used (MG-REQ-0681.5, MG-REQ-0682).
    Python(#[from] mergus_engine_polars::PythonError),
    /// A file or directory of the project cannot be read.
    Unreadable(Text),
    /// A port failed with a failure that has a code, such as that of its kind (MG-REQ-0153).
    Port(mergus_ports::PortError),
    /// A defect of Mergus itself.
    Internal(Text),
}

impl From<SettingError> for CommandError {
    fn from(error: SettingError) -> Self {
        match error {
            SettingError::InvalidSetting { origin, given } => {
                Self::InvalidSetting { origin, given }
            }
            SettingError::InvalidUserConfig { path, message } => {
                Self::InvalidUserConfig { path, message }
            }
            SettingError::Unreadable(why) => Self::Unreadable(why),
        }
    }
}

impl CommandError {
    /// Returns the `MG-####` code of the error.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::Text;
    /// use mergus_runtime::CommandError;
    ///
    /// assert_eq!(CommandError::Internal(Text::verbatim("the socket closed")).code(), "MG-1304");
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
            Self::NotAProject { .. } => "MG-1320",
            Self::PortInUse { .. } => "MG-1401",
            // The words are not ones this program takes.
            Self::NoPieces => "MG-1301",
            Self::InvalidDate { .. } | Self::InvertedBackfill { .. } => "MG-0706",
            Self::Cycle(error) => error.code(),
            Self::Upkeep(error) => error.code(),
            Self::Misplaced(problem) => problem.code,
            Self::Python(error) => error.code(),
        }
    }

    /// Returns the hint of the error when it is more precise than the catalog's: for an
    /// invalid command line, the valid word to use (MG-REQ-0297).
    pub(crate) fn hint(&self) -> Option<Text> {
        match self {
            Self::Usage(error) => Some(error.hint()),
            Self::InvalidName { suggestion, .. } => Some(text!("runtime-use", name = suggestion)),
            Self::Cycle(error) => error.hint(),
            Self::Misplaced(problem) => problem.hint.clone(),
            Self::NoPieces => Some(text!("runtime-hint-released")),
            Self::UnknownCode {
                closest: Some(closest),
                ..
            } => Some(text!("runtime-use", name = closest)),
            Self::ProjectNotFound { .. }
            | Self::NotAProject { .. }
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
            _ => Vec::new(),
        }
    }
}

impl Told for CommandError {
    fn text(&self) -> Text {
        match self {
            Self::Usage(error) => error.text(),
            Self::InvalidName {
                kind,
                name,
                suggestion,
            } => text!("runtime-invalid-name", kind, name, suggestion),
            Self::NameTaken { name, path } => text!("runtime-name-taken", name, path),
            Self::FileExists { path } => text!("runtime-file-exists", path),
            Self::Unwritable { path, message } => text!("runtime-unwritable", path, message),
            Self::ProjectNotFound { start } => text!("runtime-project-not-found", start),
            Self::NotAProject { given } => text!("runtime-not-a-project", given),
            Self::UnknownCode { given, closest } => {
                text!("runtime-unknown-code", given).suggesting(*closest)
            }
            Self::InvalidSetting { origin, given } => {
                text!("runtime-invalid-setting", origin, given)
            }
            Self::InvalidUserConfig { path, message } => {
                text!("runtime-invalid-user-config", path, message)
            }
            Self::IdempotencyConflict { key } => text!("runtime-idempotency-conflict", key),
            Self::IdempotencyClaimed { key } => text!("runtime-idempotency-claimed", key),
            Self::PortInUse { port } => text!("runtime-port-in-use", port),
            Self::NoPieces => text!("runtime-no-pieces"),
            Self::InvalidDate { option, given } => text!("runtime-invalid-date", option, given),
            Self::InvertedBackfill { from, to } => text!("runtime-inverted-backfill", to, from),
            Self::Cycle(error) => error.text(),
            Self::Upkeep(error) => error.text(),
            Self::Misplaced(problem) => problem.message.clone(),
            Self::Python(error) => error.text(),
            Self::Unreadable(detail) => text!("runtime-unreadable", detail),
            Self::Port(error) => error.text(),
            Self::Internal(detail) => text!("runtime-internal", detail),
        }
    }
}

displayed!(CommandError);

/// The line of `error` when the catalog cannot say more about it.
pub(crate) fn unexpected(error: &CommandError) -> Text {
    text!("runtime-unexpected", code = error.code(), error)
}

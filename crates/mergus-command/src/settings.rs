//! Settings (MG-REQ-1309, MG-REQ-1351): in phase 0.2 only `max_parallel`, from the flag, the
//! variable, the user configuration file or the default, in that order.

use mergus_contracts::{Text, Told, Value, text};
use std::num::NonZeroU32;
use std::path::PathBuf;

use mergus_ports::{Environment, FileSystem, PortError};
use mergus_project::toml_to_json;

use mergus_contracts::names::BINARY;

/// The key of `max_parallel` in the user configuration file.
const MAX_PARALLEL_KEY: &str = "max_parallel";

/// The default `max_parallel` (MG-REQ-1351).
pub const DEFAULT_MAX_PARALLEL: NonZeroU32 = NonZeroU32::MIN.saturating_add(3);

/// Where the value of a setting comes from (MG-REQ-1309).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The flag of the command line.
    Flag(&'static str),
    /// An environment variable.
    Variable(String),
    /// The user configuration file.
    UserFile(PathBuf),
    /// The default.
    Default,
}

impl Origin {
    /// How a message names the origin.
    #[must_use]
    pub fn describe(&self) -> Text {
        match self {
            Self::Flag(flag) => text!("command-the-flag", flag),
            Self::Variable(name) => text!("command-the-variable", name),
            Self::UserFile(path) => text!("command-file", file = path.display()),
            Self::Default => text!("command-the-default"),
        }
    }
}

/// Why a setting cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingError {
    /// It has a value it does not allow (MG-REQ-1351).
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
    /// The user configuration file cannot be read.
    Unreadable(Text),
}

/// The value of `max_parallel` and where it comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaxParallel {
    /// The value.
    pub value: NonZeroU32,
    /// Where it comes from.
    pub origin: Origin,
}

/// Resolves `max_parallel`: `flag` is the value of `--max-parallel` when it is given.
///
/// # Errors
///
/// Fails with [`SettingError::InvalidSetting`] when the first level that sets it gives a value
/// that is not an integer from 1, and with [`SettingError::InvalidUserConfig`] when the user
/// configuration file is not TOML or has an unknown key, whatever level wins.
pub fn max_parallel(
    flag: Option<(&'static str, &str)>,
    environment: &dyn Environment,
    files: &dyn FileSystem,
) -> Result<MaxParallel, SettingError> {
    let file = user_file(environment, files)?;
    let variable = format!("{}_MAX_PARALLEL", BINARY.to_ascii_uppercase());
    let (text, origin) = if let Some((name, value)) = flag {
        (value.to_owned(), Origin::Flag(name))
    } else if let Some(value) = environment.var(&variable) {
        (value, Origin::Variable(variable))
    } else if let Some((value, path)) = file {
        (value, Origin::UserFile(path))
    } else {
        return Ok(MaxParallel {
            value: DEFAULT_MAX_PARALLEL,
            origin: Origin::Default,
        });
    };
    let value = text
        .trim()
        .parse::<NonZeroU32>()
        .map_err(|_| SettingError::InvalidSetting {
            origin: origin.describe(),
            given: text.clone(),
        })?;
    Ok(MaxParallel { value, origin })
}

/// The value of `max_parallel` in the user configuration file, as text, and the path of the
/// file; `None` when there is no file or it does not set the key. A missing file is empty.
fn user_file(
    environment: &dyn Environment,
    files: &dyn FileSystem,
) -> Result<Option<(String, PathBuf)>, SettingError> {
    let Some(directory) = environment.config_dir() else {
        return Ok(None);
    };
    let path = directory.join(BINARY).join("config.toml");
    let bytes = match files.read(&path) {
        Ok(bytes) => bytes,
        Err(PortError::NotFound(_)) => return Ok(None),
        Err(error) => return Err(SettingError::Unreadable(error.text())),
    };
    let invalid = |message: Text| SettingError::InvalidUserConfig {
        path: path.display().to_string(),
        message,
    };
    let text = String::from_utf8(bytes).map_err(|_| invalid(text!("command-not-utf8")))?;
    let value = toml_to_json(&path.display().to_string(), &text).map_err(|problems| {
        let problems = problems.iter().map(Told::text).collect();
        invalid(text!(
            "command-problems",
            problems = Value::Listed(problems, "; ")
        ))
    })?;
    let Some(table) = value.as_object() else {
        return Err(invalid(text!("command-not-a-table")));
    };
    if let Some(key) = table.keys().find(|key| *key != MAX_PARALLEL_KEY) {
        return Err(invalid(text!(
            "command-unknown-key",
            key,
            only = MAX_PARALLEL_KEY
        )));
    }
    Ok(table.get(MAX_PARALLEL_KEY).map(|value| {
        let text = if let Some(number) = value.as_i64() {
            number.to_string()
        } else if let Some(text) = value.as_str() {
            format!("\"{text}\"")
        } else {
            value.to_string()
        };
        (text, path)
    }))
}

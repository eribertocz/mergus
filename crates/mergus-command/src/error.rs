//! Why a command line is refused, always with the code `MG-1301` (MG-REQ-0297).

use crate::table::{AT, BASE, LIMIT, LIMITS, OFFSET, PORT, RETRIES_LEFT};

/// What to do instead of giving a secret value as an argument.
const SECRET_HINT: &str = "Give only the name, and write the value on standard input.";

/// A command line that no command takes.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum UsageError {
    /// The command line names an unknown command (MG-REQ-0297).
    #[error("unknown command `{given}`; did you mean `{closest}`?")]
    UnknownCommand {
        /// The word given.
        given: String,
        /// The closest command (MG-REQ-0359).
        closest: &'static str,
    },
    /// The command line names an unknown option, or gives a value to one that takes none.
    #[error("unknown option `{given}`; did you mean `{closest}`?")]
    UnknownOption {
        /// The word given.
        given: String,
        /// The closest option (MG-REQ-0359).
        closest: &'static str,
    },
    /// The command line gives an argument the command does not take.
    #[error("unexpected argument `{given}`: `{command}` takes no more arguments")]
    UnexpectedArgument {
        /// The argument given.
        given: String,
        /// The command.
        command: &'static str,
    },
    /// The command line asks for two options that exclude each other (MG-REQ-1347.4).
    #[error("`{first}` and `{second}` cannot be used together")]
    ConflictingOptions {
        /// The first option.
        first: &'static str,
        /// The second option.
        second: &'static str,
    },
    /// The command line names no command.
    #[error("no command given; did you mean `{closest}`?")]
    MissingCommand {
        /// The command to suggest.
        closest: &'static str,
    },
    /// An option is given without its value.
    #[error("option `{option}` needs a value")]
    MissingValue {
        /// The option.
        option: &'static str,
    },
    /// An option that may be given once is given twice.
    #[error("option `{option}` is given more than once")]
    RepeatedOption {
        /// The option.
        option: &'static str,
    },
    /// An argument is given a value it does not allow.
    #[error("`{given}` is not a value of `{argument}`")]
    InvalidValue {
        /// The argument.
        argument: &'static str,
        /// The value given.
        given: String,
        /// The closest allowed value (MG-REQ-0359).
        closest: &'static str,
    },
    /// A run limit is not in its format (MG-REQ-0718.1).
    #[error("`{given}` is not a value of `{option}`")]
    InvalidLimit {
        /// The option.
        option: &'static str,
        /// The value given.
        given: String,
    },
    /// `secret set` is given a word it does not take, which may be the value; the word is
    /// never shown (MG-REQ-1007.5).
    #[error(
        "`secret set` takes only the name of the secret; the value is read from standard input"
    )]
    SecretArgument,
    /// The reason of `--reason` is empty, only white space or longer than its limit
    /// (MG-REQ-0233.1).
    #[error("the reason of `--reason` must hold text of at most {limit} characters")]
    InvalidReason {
        /// The most characters a reason may have.
        limit: usize,
    },
    /// A required argument is missing.
    #[error("`{command}` needs the argument `{argument}`")]
    MissingArgument {
        /// The argument.
        argument: &'static str,
        /// The command.
        command: &'static str,
    },
}

impl UsageError {
    /// The `MG-####` code of the error.
    #[must_use]
    pub fn code(&self) -> &'static str {
        "MG-1301"
    }

    /// The valid word to use, or what to give instead (MG-REQ-0297).
    #[must_use]
    pub fn hint(&self) -> String {
        match self {
            Self::UnknownCommand { closest, .. }
            | Self::UnknownOption { closest, .. }
            | Self::MissingCommand { closest }
            | Self::InvalidValue { closest, .. } => format!("Use `{closest}`."),
            Self::MissingValue { option } => format!("Write the value after `{option}`."),
            Self::InvalidLimit { option, .. } => limit_hint(option).to_owned(),
            Self::RepeatedOption { option } => format!("Give `{option}` once."),
            Self::InvalidReason { limit } => format!(
                "Give `--reason` a text of 1 to {limit} characters that is not only white space."
            ),
            Self::MissingArgument { argument, command } => missing_hint(command, argument),
            Self::UnexpectedArgument { given, .. } => format!("Remove `{given}`."),
            Self::SecretArgument => SECRET_HINT.to_owned(),
            Self::ConflictingOptions { first, second } => {
                format!("Remove `{first}` or `{second}`.")
            }
        }
    }
}

/// What to give when `command` misses `argument`: `schema` a command name or `--all`,
/// `lineage` one direction (MG-REQ-1122.1).
fn missing_hint(command: &str, argument: &str) -> String {
    match command {
        "schema" => "Name a command, or give `--all`.".to_owned(),
        "lineage" => "Give `--upstream` or `--downstream`.".to_owned(),
        _ => format!("Give `{argument}`."),
    }
}

/// What to give the limit option `option` (MG-REQ-0718.1).
fn limit_hint(option: &str) -> &'static str {
    if [RETRIES_LEFT, LIMIT, OFFSET].contains(&option) {
        "Give an integer from 0, such as `3`."
    } else if option == LIMITS[0] {
        "Give a positive integer and `s`, `m` or `h`, such as `30m`."
    } else if option == AT {
        "Give an RFC 3339 time with an offset, such as `2026-11-22T10:00:00Z`."
    } else if option == PORT {
        "Give a port from 1 to 65535, such as `4173`."
    } else if option == BASE {
        "Give an `https` address, such as `https://mergus.example.com`."
    } else {
        "Give a positive integer, such as `1000`."
    }
}

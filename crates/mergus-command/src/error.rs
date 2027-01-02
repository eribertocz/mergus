//! Why a command line is refused, always with the code `MG-1301` (MG-REQ-0297).

use mergus_contracts::{Text, Told, displayed, text};

use crate::table::{AT, BASE, LIMIT, LIMITS, OFFSET, PORT, RETRIES_LEFT};

/// A command line that no command takes.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum UsageError {
    /// The command line names an unknown command (MG-REQ-0297).
    UnknownCommand {
        /// The word given.
        given: String,
        /// The closest command (MG-REQ-0359).
        closest: &'static str,
    },
    /// The command line names an unknown option, or gives a value to one that takes none.
    UnknownOption {
        /// The word given.
        given: String,
        /// The closest option (MG-REQ-0359).
        closest: &'static str,
    },
    /// The command line gives an argument the command does not take.
    UnexpectedArgument {
        /// The argument given.
        given: String,
        /// The command.
        command: &'static str,
    },
    /// The command line asks for two options that exclude each other (MG-REQ-1347.4).
    ConflictingOptions {
        /// The first option.
        first: &'static str,
        /// The second option.
        second: &'static str,
    },
    /// The command line names no command.
    MissingCommand {
        /// The command to suggest.
        closest: &'static str,
    },
    /// An option is given without its value.
    MissingValue {
        /// The option.
        option: &'static str,
    },
    /// An option that may be given once is given twice.
    RepeatedOption {
        /// The option.
        option: &'static str,
    },
    /// An argument is given a value it does not allow.
    InvalidValue {
        /// The argument.
        argument: &'static str,
        /// The value given.
        given: String,
        /// The closest allowed value (MG-REQ-0359).
        closest: &'static str,
    },
    /// A run limit is not in its format (MG-REQ-0718.1).
    InvalidLimit {
        /// The option.
        option: &'static str,
        /// The value given.
        given: String,
    },
    /// The value of an `--at` that takes a version of the store names none (MG-REQ-0552.3).
    InvalidVersion {
        /// The value given.
        given: String,
    },
    /// An argument that takes the name of a secret is given another text, which may be the value
    /// of the secret and is never shown (MG-REQ-1002).
    NotASecretName {
        /// The argument.
        argument: &'static str,
    },
    /// `secret set` is given a word it does not take, which may be the value; the word is
    /// never shown (MG-REQ-1007.5).
    SecretArgument,
    /// The reason of `--reason` is empty, only white space or longer than its limit
    /// (MG-REQ-0233.1).
    InvalidReason {
        /// The most characters a reason may have.
        limit: usize,
    },
    /// A required argument is missing.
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
    pub fn hint(&self) -> Text {
        match self {
            Self::UnknownCommand { closest, .. }
            | Self::UnknownOption { closest, .. }
            | Self::MissingCommand { closest }
            | Self::InvalidValue { closest, .. } => {
                text!("command-hint-use", closest)
            }
            Self::MissingValue { option } => {
                text!("command-hint-write-value", option)
            }
            Self::InvalidLimit { option, .. } => limit_hint(option),
            Self::InvalidVersion { .. } => text!("command-hint-version"),
            Self::RepeatedOption { option } => {
                text!("command-hint-give-once", option)
            }
            Self::InvalidReason { limit } => text!("command-hint-reason", limit),
            Self::MissingArgument { argument, command } => missing_hint(command, argument),
            Self::UnexpectedArgument { given, .. } => {
                text!("command-hint-remove", given)
            }
            Self::SecretArgument => text!("command-hint-secret"),
            Self::NotASecretName { .. } => text!("command-hint-secret-name"),
            Self::ConflictingOptions { first, second } => {
                text!("command-hint-remove-one", first, second)
            }
        }
    }
}

impl Told for UsageError {
    /// What is wrong with the command line.
    fn text(&self) -> Text {
        match self {
            Self::UnknownCommand { given, closest } => {
                text!("command-unknown-command", given, closest)
            }
            Self::UnknownOption { given, closest } => {
                text!("command-unknown-option", given, closest)
            }
            Self::UnexpectedArgument { given, command } => {
                text!("command-unexpected-argument", given, command)
            }
            Self::ConflictingOptions { first, second } => {
                text!("command-conflicting-options", first, second)
            }
            Self::MissingCommand { closest } => {
                text!("command-missing-command", closest)
            }
            Self::MissingValue { option } => {
                text!("command-missing-value", option)
            }
            Self::RepeatedOption { option } => {
                text!("command-repeated-option", option)
            }
            Self::InvalidValue {
                argument, given, ..
            } => text!("command-invalid-value", given, argument),
            Self::InvalidLimit { option, given } => text!("command-invalid-limit", given, option),
            Self::InvalidVersion { given } => text!("command-invalid-limit", given, option = AT),
            Self::SecretArgument => text!("command-secret-argument"),
            Self::NotASecretName { argument } => text!("command-not-a-secret-name", argument),
            Self::InvalidReason { limit } => {
                text!("command-invalid-reason", limit)
            }
            Self::MissingArgument { argument, command } => {
                text!("command-missing-argument", command, argument)
            }
        }
    }
}

displayed!(UsageError);

/// What to give when `command` misses `argument`: `schema` a command name or `--all`,
/// `lineage` one direction (MG-REQ-1122.1).
fn missing_hint(command: &str, argument: &str) -> Text {
    match command {
        "schema" => text!("command-hint-schema"),
        "lineage" => text!("command-hint-lineage"),
        _ => text!("command-hint-give", argument),
    }
}

/// What to give the limit option `option` (MG-REQ-0718.1).
fn limit_hint(option: &str) -> Text {
    if [RETRIES_LEFT, LIMIT, OFFSET].contains(&option) {
        text!("command-hint-from-zero")
    } else if option == LIMITS[0] {
        text!("command-hint-duration")
    } else if option == AT {
        text!("command-hint-time")
    } else if option == PORT {
        text!("command-hint-port")
    } else if option == BASE {
        text!("command-hint-base")
    } else {
        text!("command-hint-positive")
    }
}

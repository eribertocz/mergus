//! Why a command line is refused, always with the code `MG-1301` (MG-REQ-0297).

use std::fmt;

use mergus_contracts::{Language, Text};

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

    /// What is wrong with the command line.
    #[must_use]
    pub fn text(&self) -> Text {
        match self {
            Self::UnknownCommand { given, closest } => Text::new("command-unknown-command")
                .with("given", given)
                .with("closest", *closest),
            Self::UnknownOption { given, closest } => Text::new("command-unknown-option")
                .with("given", given)
                .with("closest", *closest),
            Self::UnexpectedArgument { given, command } => {
                Text::new("command-unexpected-argument")
                    .with("given", given)
                    .with("command", *command)
            }
            Self::ConflictingOptions { first, second } => Text::new("command-conflicting-options")
                .with("first", *first)
                .with("second", *second),
            Self::MissingCommand { closest } => {
                Text::new("command-missing-command").with("closest", *closest)
            }
            Self::MissingValue { option } => {
                Text::new("command-missing-value").with("option", *option)
            }
            Self::RepeatedOption { option } => {
                Text::new("command-repeated-option").with("option", *option)
            }
            Self::InvalidValue {
                argument, given, ..
            } => Text::new("command-invalid-value")
                .with("given", given)
                .with("argument", *argument),
            Self::InvalidLimit { option, given } => Text::new("command-invalid-limit")
                .with("given", given)
                .with("option", *option),
            Self::SecretArgument => Text::new("command-secret-argument"),
            Self::InvalidReason { limit } => {
                Text::new("command-invalid-reason").with("limit", *limit)
            }
            Self::MissingArgument { argument, command } => Text::new("command-missing-argument")
                .with("command", *command)
                .with("argument", *argument),
        }
    }

    /// The valid word to use, or what to give instead (MG-REQ-0297).
    #[must_use]
    pub fn hint(&self) -> Text {
        match self {
            Self::UnknownCommand { closest, .. }
            | Self::UnknownOption { closest, .. }
            | Self::MissingCommand { closest }
            | Self::InvalidValue { closest, .. } => {
                Text::new("command-hint-use").with("closest", *closest)
            }
            Self::MissingValue { option } => {
                Text::new("command-hint-write-value").with("option", *option)
            }
            Self::InvalidLimit { option, .. } => limit_hint(option),
            Self::RepeatedOption { option } => {
                Text::new("command-hint-give-once").with("option", *option)
            }
            Self::InvalidReason { limit } => {
                Text::new("command-hint-reason").with("limit", *limit)
            }
            Self::MissingArgument { argument, command } => missing_hint(command, argument),
            Self::UnexpectedArgument { given, .. } => {
                Text::new("command-hint-remove").with("given", given)
            }
            Self::SecretArgument => Text::new("command-hint-secret"),
            Self::ConflictingOptions { first, second } => Text::new("command-hint-remove-one")
                .with("first", *first)
                .with("second", *second),
        }
    }
}

/// English, for logs and records (MG-REQ-1320.2).
impl fmt::Display for UsageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.text().render(Language::English))
    }
}

/// What to give when `command` misses `argument`: `schema` a command name or `--all`,
/// `lineage` one direction (MG-REQ-1122.1).
fn missing_hint(command: &str, argument: &str) -> Text {
    match command {
        "schema" => Text::new("command-hint-schema"),
        "lineage" => Text::new("command-hint-lineage"),
        _ => Text::new("command-hint-give").with("argument", argument),
    }
}

/// What to give the limit option `option` (MG-REQ-0718.1).
fn limit_hint(option: &str) -> Text {
    if [RETRIES_LEFT, LIMIT, OFFSET].contains(&option) {
        Text::new("command-hint-from-zero")
    } else if option == LIMITS[0] {
        Text::new("command-hint-duration")
    } else if option == AT {
        Text::new("command-hint-time")
    } else if option == PORT {
        Text::new("command-hint-port")
    } else if option == BASE {
        Text::new("command-hint-base")
    } else {
        Text::new("command-hint-positive")
    }
}

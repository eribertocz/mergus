//! The request of a command.

use super::{Command, CommandError};
use crate::commands::args::{self, hide_value, unknown_option};
use crate::commands::table::Kind;

/// One argument of a request. A value is only ever a value: whatever a person or an agent
/// typed, it never becomes an option or the name of another command.
///
/// # Examples
///
/// ```
/// use mergus_runtime::{Argument, Request, RunRequest};
///
/// // As the value of an option, it is one; as the name of a model, no command line says it.
/// let request = RunRequest::new([Argument::Option("--exclude", "--force-schema")]).unwrap();
/// assert_eq!(request.words(), ["run", "--exclude=--force-schema"]);
/// let error = RunRequest::new([Argument::Positional("--force-schema")]).unwrap_err();
/// assert_eq!(error.code(), "MG-1301");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Argument<'a> {
    /// A value by its position, such as a model or an environment.
    Positional(&'a str),
    /// An option, such as `--env`, and its value.
    Option(&'a str, &'a str),
    /// An option without a value, such as `--yes`.
    Flag(&'a str),
}

/// The arguments of one command, checked against the table of commands: a request that exists
/// names only options of its command, with valid values that do not exclude each other.
///
/// # Examples
///
/// ```
/// use mergus_runtime::{Argument, Command, Request, RollbackRequest};
///
/// let arguments = [Argument::Positional("prod"), Argument::Flag("--yes")];
/// let request = RollbackRequest::new(arguments).unwrap();
/// assert_eq!(request.words(), ["rollback", "prod", "--yes"]);
/// assert_eq!(RollbackRequest::COMMAND, Command::Rollback);
///
/// let error = RollbackRequest::new([Argument::Flag("--force")]).unwrap_err();
/// assert_eq!(error.code(), "MG-1301");
/// ```
pub trait Request: Sized {
    /// The command it is of.
    const COMMAND: Command;

    /// The request of the command with `arguments`, its positional ones in their order.
    ///
    /// # Errors
    ///
    /// Fails with [`CommandError`] code `MG-1301` for an option, a value or a combination the
    /// command does not take, and for a positional value that starts with `-`, which no command
    /// line can write.
    fn new<'a>(arguments: impl IntoIterator<Item = Argument<'a>>) -> Result<Self, CommandError>;

    /// The command line of the request, without the name of the binary: what `run_started`
    /// carries, and what a person can run in a terminal for the same result (MG-REQ-1405).
    fn words(&self) -> &[String];
}

/// The command line of `command` with `arguments`, once it is checked.
pub(super) fn checked<'a>(
    command: Command,
    arguments: impl IntoIterator<Item = Argument<'a>>,
) -> Result<Vec<String>, CommandError> {
    let name = command.name();
    let mut words: Vec<String> = name.split(' ').map(str::to_owned).collect();
    for argument in arguments {
        words.push(written(command, argument).map_err(|error| hide_value(command, error))?);
    }
    let found = args::parse(&words)?.command;
    if found == command {
        return Ok(words);
    }
    // Such as `schedule` with `pause`, which is the command `schedule pause`.
    Err(CommandError::UnexpectedArgument {
        given: found.name().to_owned(),
        command: name,
    })
}

/// `argument` of `command` as one word, which the command line reads as that argument only.
fn written(command: Command, argument: Argument<'_>) -> Result<String, CommandError> {
    let takes = |kind: Kind, name: &str| {
        let mut arguments = command.arguments().iter();
        arguments.any(|spec| spec.kind == kind && spec.name == name)
    };
    match argument {
        Argument::Positional(value) if !value.starts_with('-') => Ok(value.to_owned()),
        Argument::Option(name, value) if takes(Kind::Option, name) => Ok(format!("{name}={value}")),
        Argument::Flag(name) if takes(Kind::Flag, name) => Ok(name.to_owned()),
        Argument::Positional(given) | Argument::Option(given, _) | Argument::Flag(given) => {
            Err(unknown_option(command, given))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Argument, checked};
    use crate::commands::args::parse;
    use crate::commands::error::CommandError;
    use crate::commands::table::{ALL, Command, Kind};

    /// What a person or an agent may type where a value goes.
    const TYPED: [&str; 14] = [
        "--yes",
        "--force-schema",
        "--env=prod",
        "--help",
        "-h",
        "--version",
        "--json",
        "-",
        "--",
        "verify",
        "status",
        "pause",
        "a b=c",
        "",
    ];

    /// Every argument of every command, given each of these values, is refused or is exactly
    /// that value: no option is added and the command stays the same.
    #[test]
    fn mg_req_1405_a_value_of_a_request_is_always_a_value() {
        let mut kept = 0;
        for command in ALL {
            for spec in command.arguments() {
                for typed in TYPED {
                    let argument = match spec.kind {
                        Kind::Positional => Argument::Positional(typed),
                        Kind::Option => Argument::Option(spec.name, typed),
                        Kind::Flag => Argument::Flag(typed),
                    };
                    // The other arguments the command needs, so that only this one can stop it.
                    let needed = command.arguments().iter().filter(|other| other.required);
                    let needed = needed.filter(|other| other.name != spec.name);
                    let others = needed.map(|other| match other.kind {
                        Kind::Positional => Argument::Positional("x"),
                        Kind::Option => Argument::Option(other.name, "x"),
                        Kind::Flag => Argument::Flag(other.name),
                    });
                    let given: Vec<Argument<'_>> = others.chain([argument]).collect();
                    let words = match checked(command, given.iter().copied()) {
                        Ok(words) => words,
                        Err(error) => {
                            assert_eq!(error.code(), "MG-1301", "{command:?} {given:?}");
                            continue;
                        }
                    };
                    let read = parse(&words).unwrap();
                    assert_eq!(read.command, command, "{words:?}");
                    assert_eq!(read.given().len(), given.len(), "{words:?}");
                    let is_kept = match argument {
                        Argument::Flag(name) => read.flag(name),
                        _ => read.given().iter().any(|(_, value)| value == typed),
                    };
                    assert!(is_kept, "{words:?}");
                    assert!(crate::commands::args::help(&words).is_none(), "{words:?}");
                    kept += 1;
                }
            }
        }
        assert!(kept > 100, "{kept}");
    }

    /// An option is named, not written with its value or as another kind of argument, and the
    /// value of a secret is in no error (MG-REQ-1007.5).
    #[test]
    fn mg_req_0116_1_an_argument_is_of_its_kind() {
        use crate::Command;
        for argument in [
            Argument::Flag("--env"),
            Argument::Flag("--env=prod"),
            Argument::Flag("orders"),
            Argument::Option("--yes", ""),
            Argument::Option("orders", "x"),
            Argument::Option("--env=prod", "x"),
        ] {
            let error = checked(Command::Rollback, [argument]).unwrap_err();
            assert!(error.to_string().starts_with("unknown option"), "{error}");
        }
        let error = checked(Command::SecretSet, [Argument::Positional("-p4ss")]).unwrap_err();
        assert!(!error.to_string().contains("p4ss"), "{error}");
    }

    /// An option the command does not take is refused with the closest one it takes, never the
    /// name of a value given by its place.
    #[test]
    fn mg_req_0359_an_unknown_option_names_the_closest_one() {
        for (given, closest) in [("--parm", "--param"), ("--mdel", "--step")] {
            let error = checked(Command::Preview, [Argument::Flag(given)]).unwrap_err();
            let expected = CommandError::UnknownOption {
                given: given.to_owned(),
                closest,
            };
            assert_eq!(error.to_string(), expected.to_string());
        }
    }
}

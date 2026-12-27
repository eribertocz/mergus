//! The command line (MG-REQ-0297), read against the table of [`crate::table`].

mod checks;
mod global;
mod help;

use mergus_project::closest_name;

use crate::error::UsageError;
use crate::table::{Argument, Command, JSON, Kind, LANG, NAMES, QUIET, VERBOSE};
use checks::{check_value, exclusive};
pub use global::Presentation;
pub use global::wants_version;
pub use help::{Help, help};

/// The commands in the order they are suggested when nothing is closer.
const SUGGESTED: [&str; 13] = [
    "validate",
    "init",
    "new model",
    "add source",
    "schema",
    "plan",
    "run",
    "backfill",
    "ls",
    "explain",
    "secret set",
    "audit verify",
    "backup verify",
];

/// The options every command accepts.
const GLOBAL: [&str; 4] = [JSON, QUIET, VERBOSE, LANG];

/// The words of `args` that are neither an option nor the value of `--lang`, the one option
/// with a value that may come before the command, each with its position.
fn words(args: &[String]) -> impl Iterator<Item = (usize, &String)> {
    let values = args.iter().scan(false, |value, argument| {
        Some(std::mem::replace(value, argument == LANG))
    });
    let words = args.iter().enumerate().zip(values);
    words
        .filter(|((_, argument), value)| !value && !argument.starts_with('-'))
        .map(|(word, _)| word)
}

/// How much human output a run shows (MG-REQ-1347.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Verbosity {
    /// Only errors.
    Quiet,
    /// The default.
    #[default]
    Normal,
    /// Also one line per stage with its duration.
    Verbose,
}

/// A parsed command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invocation {
    /// The command to run.
    pub command: Command,
    /// How much human output to show (MG-REQ-1347.3).
    pub verbosity: Verbosity,
    /// The arguments given, by name; a flag has an empty value.
    given: Vec<(&'static str, String)>,
    /// The words of the command line it was read from.
    words: Vec<String>,
}

impl Invocation {
    /// The words of the command line it was read from, without the name of the binary.
    pub fn words(&self) -> &[String] {
        &self.words
    }

    /// Returns whether the flag `name` is given.
    pub fn flag(&self, name: &str) -> bool {
        self.value(name).is_some()
    }

    /// Returns every value given to the argument `name`, in order.
    pub fn values(&self, name: &str) -> Vec<&str> {
        self.given
            .iter()
            .filter(|(given, _)| *given == name)
            .map(|(_, value)| value.as_str())
            .collect()
    }

    /// Returns every argument given, by name, in the order given.
    pub fn given(&self) -> &[(&'static str, String)] {
        &self.given
    }

    /// Returns the value given to the option or positional argument `name`.
    pub fn value(&self, name: &str) -> Option<&str> {
        self.given
            .iter()
            .find(|(given, _)| *given == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Parses the arguments after the program name.
///
/// # Errors
///
/// Fails with [`UsageError`] code `MG-1301` when no command or an unknown one is given, for the
/// first argument the command does not accept, for a missing or disallowed value, for a
/// missing required argument, and for options that exclude each other (MG-REQ-1347.4).
pub fn parse(args: &[String]) -> Result<Invocation, UsageError> {
    let (command, words) = find_command(args)?;
    arguments(command, args, &words).map_err(|error| hide_value(command, error))
}

/// Replaces an error that would show a word `secret set` does not take, which may be the
/// value, by one that shows no word (MG-REQ-1007.5).
pub fn hide_value(command: Command, error: UsageError) -> UsageError {
    match error {
        UsageError::UnknownOption { .. } | UsageError::UnexpectedArgument { .. }
            if command == Command::SecretSet =>
        {
            UsageError::SecretArgument
        }
        error => error,
    }
}

/// Reads the arguments of `command`: every word of `args` but the `words` of its name.
fn arguments(command: Command, args: &[String], words: &[usize]) -> Result<Invocation, UsageError> {
    let mut given: Vec<(&'static str, String)> = Vec::new();
    let mut rest = args
        .iter()
        .enumerate()
        .filter(|(index, _)| !words.contains(index))
        .map(|(_, argument)| argument);
    let mut positionals = Vec::new();
    while let Some(argument) = rest.next() {
        if argument.starts_with('-') {
            let (spec, value) = dashed(command, argument, &mut rest)?;
            if !spec.repeatable && given.iter().any(|(name, _)| *name == spec.name) {
                if spec.kind == Kind::Flag {
                    continue;
                }
                return Err(UsageError::RepeatedOption { option: spec.name });
            }
            given.push((spec.name, value));
        } else {
            positionals.push(argument.clone());
        }
    }
    for (spec, value) in assign(command, positionals)? {
        given.push((spec.name, value));
    }
    for (name, value) in &given {
        check_value(command, name, value)?;
    }
    complete(command, &given)?;
    let invocation = Invocation {
        command,
        verbosity: Verbosity::Normal,
        given,
        words: args.to_vec(),
    };
    exclusive(&invocation)?;
    crate::values::forced(&invocation)?;
    Ok(Invocation {
        verbosity: verbosity(invocation.flag(QUIET), invocation.flag(VERBOSE))?,
        ..invocation
    })
}

/// Checks that `given` has every argument `command` needs.
fn complete(command: Command, given: &[(&'static str, String)]) -> Result<(), UsageError> {
    let missing = command
        .arguments()
        .iter()
        .find(|spec| spec.required && !given.iter().any(|(name, _)| *name == spec.name));
    match missing {
        Some(missing) => Err(UsageError::MissingArgument {
            argument: missing.name,
            command: command.name(),
        }),
        None => Ok(()),
    }
}

/// Finds the command: the first word, or the first two for `new model` and `add source`.
/// Returns it with the positions of its words.
fn find_command(args: &[String]) -> Result<(Command, Vec<usize>), UsageError> {
    let Some((first, _)) = words(args).next() else {
        if let Some(unknown) = args.iter().find(|argument| !global::is_global(argument)) {
            return Err(UsageError::UnknownOption {
                given: unknown.clone(),
                closest: closest(unknown, &GLOBAL),
            });
        }
        return Err(UsageError::MissingCommand {
            closest: SUGGESTED[0],
        });
    };
    let word = args[first].as_str();
    if let Some(status) = run_status(args, first) {
        return Ok((Command::RunStatus, vec![first, status]));
    }
    let second = args
        .get(first + 1)
        .filter(|argument| !argument.starts_with('-'));
    let two = second.and_then(|second| Command::named(&format!("{word} {second}")));
    let one = Command::named(word);
    // `audit verify` stays a command; with `--at` it audits a table named `verify`
    // (MG-REQ-1123.1). A second word after `schedule` names its subcommand (MG-REQ-0750).
    let at = args.iter().any(|argument| {
        argument == crate::table::AT || argument.starts_with(&format!("{}=", crate::table::AT))
    });
    match (one, two) {
        (Some(one @ (Command::Audit | Command::Schedule)), Some(command))
            if one == Command::Schedule || !at =>
        {
            return Ok((command, vec![first, first + 1]));
        }
        (Some(command), _) => return Ok((command, vec![first])),
        (None, Some(command)) => return Ok((command, vec![first, first + 1])),
        (None, None) => {}
    }
    let closest = NAMES
        .iter()
        .find(|name| name.split(' ').next() == Some(word))
        .copied()
        .unwrap_or_else(|| closest(word, &SUGGESTED));
    Err(UsageError::UnknownCommand {
        given: word.to_owned(),
        closest,
    })
}

/// The position of `status` when the words after `run`, at `first`, are `status` and exactly
/// one other positional argument, options anywhere: the command is then `run status`;
/// otherwise the words are a selection of `run` (MG-REQ-1316.1).
fn run_status(args: &[String], first: usize) -> Option<usize> {
    if args.get(first).map(String::as_str) != Some(Command::Run.name()) {
        return None;
    }
    // The value of every option of `run` and of `run status` is not a positional argument.
    let options: Vec<&str> = [Command::Run, Command::RunStatus]
        .iter()
        .flat_map(|command| command.arguments())
        .filter(|spec| spec.kind == Kind::Option)
        .map(|spec| spec.name)
        .collect();
    let mut positions = Vec::new();
    let mut value_next = false;
    for (index, argument) in args.iter().enumerate().skip(first + 1) {
        if std::mem::take(&mut value_next) {
            continue;
        }
        if argument.starts_with('-') {
            value_next = options.contains(&argument.as_str());
        } else {
            positions.push(index);
        }
    }
    match positions.as_slice() {
        [status, _] if args[*status] == "status" => Some(*status),
        _ => None,
    }
}

/// The error of `given`, which `command` does not take as an option, naming the closest one.
pub fn unknown_option(command: Command, given: &str) -> UsageError {
    let arguments = command.arguments().iter();
    let options = arguments.filter(|spec| spec.kind != Kind::Positional);
    let names: Vec<&'static str> = options.map(|spec| spec.name).collect();
    UsageError::UnknownOption {
        given: given.to_owned(),
        closest: closest(given, &names),
    }
}

/// Reads the option or flag `argument` of `command`, taking the value of an option from
/// `rest` when it is not written after `=`.
fn dashed<'a>(
    command: Command,
    argument: &str,
    rest: &mut impl Iterator<Item = &'a String>,
) -> Result<(&'static Argument, String), UsageError> {
    let (name, inline) = match argument.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (argument, None),
    };
    let unknown = || unknown_option(command, argument);
    let spec = command
        .arguments()
        .iter()
        .find(|spec| spec.kind != Kind::Positional && spec.name == name)
        .ok_or_else(unknown)?;
    match (spec.kind, inline) {
        (Kind::Flag, None) => Ok((spec, String::new())),
        (Kind::Flag, Some(_)) => Err(unknown()),
        (_, Some(value)) => Ok((spec, value.to_owned())),
        (_, None) => rest
            .next()
            .map(|value| (spec, value.clone()))
            .ok_or(UsageError::MissingValue { option: spec.name }),
    }
}

/// Gives each positional word to the positional arguments of `command`, in order. The words
/// after `schema` form one command name, such as `new model`.
fn assign(
    command: Command,
    mut words: Vec<String>,
) -> Result<Vec<(&'static Argument, String)>, UsageError> {
    if command == Command::Schema && !words.is_empty() {
        words = vec![words.join(" ")];
    }
    let mut specs = command
        .arguments()
        .iter()
        .filter(|spec| spec.kind == Kind::Positional);
    let mut repeated: Option<&'static Argument> = None;
    words
        .into_iter()
        .map(|word| match repeated.or_else(|| specs.next()) {
            Some(spec) => {
                if spec.repeatable {
                    repeated = Some(spec);
                }
                Ok((spec, word))
            }
            None => Err(UsageError::UnexpectedArgument {
                given: word,
                command: command.name(),
            }),
        })
        .collect()
}

/// The verbosity of `--quiet` and `--verbose`, which exclude each other (MG-REQ-1347.4).
fn verbosity(quiet: bool, verbose: bool) -> Result<Verbosity, UsageError> {
    match (quiet, verbose) {
        (true, true) => Err(UsageError::ConflictingOptions {
            first: QUIET,
            second: VERBOSE,
        }),
        (true, false) => Ok(Verbosity::Quiet),
        (false, true) => Ok(Verbosity::Verbose),
        (false, false) => Ok(Verbosity::Normal),
    }
}

/// The candidate closest to `given`, or the first one when none is close (MG-REQ-0359).
fn closest(given: &str, candidates: &[&'static str]) -> &'static str {
    let given = given.split('=').next().unwrap_or(given);
    closest_name(given, candidates.iter().copied())
        .or_else(|| candidates.first().copied())
        .unwrap_or_default()
}

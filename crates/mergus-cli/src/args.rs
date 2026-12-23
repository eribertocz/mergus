//! The command line (MG-REQ-0297), read against the table of [`crate::commands`].

mod global;
mod help;

use mergus_project::closest_name;

use crate::commands::{self, Argument, Command, JSON, Kind, NAMES, QUIET, TIMEOUT, VERBOSE, WAIT};
use crate::error::CliError;
use crate::mode::Verbosity;
pub(crate) use global::{wants_json, wants_version};
pub(crate) use help::help;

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
const GLOBAL: [&str; 3] = [JSON, QUIET, VERBOSE];

/// A parsed command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Invocation {
    /// The command to run.
    pub(crate) command: Command,
    /// How much human output to show (MG-REQ-1347.3).
    pub(crate) verbosity: Verbosity,
    /// The arguments given, by name; a flag has an empty value.
    given: Vec<(&'static str, String)>,
}

impl Invocation {
    /// Returns whether the flag `name` is given.
    pub(crate) fn flag(&self, name: &str) -> bool {
        self.value(name).is_some()
    }

    /// Returns every value given to the argument `name`, in order.
    pub(crate) fn values(&self, name: &str) -> Vec<&str> {
        self.given
            .iter()
            .filter(|(given, _)| *given == name)
            .map(|(_, value)| value.as_str())
            .collect()
    }

    /// Returns every argument given, by name, in the order given.
    pub(crate) fn given(&self) -> &[(&'static str, String)] {
        &self.given
    }

    /// Returns the value given to the option or positional argument `name`.
    pub(crate) fn value(&self, name: &str) -> Option<&str> {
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
/// Fails with [`CliError`] code `MG-1301` when no command or an unknown one is given, for the
/// first argument the command does not accept, for a missing or disallowed value, for a
/// missing required argument, and for options that exclude each other (MG-REQ-1347.4).
pub(crate) fn parse(args: &[String]) -> Result<Invocation, CliError> {
    let (command, words) = find_command(args)?;
    arguments(command, args, &words).map_err(|error| hide_value(command, error))
}

/// Replaces an error that would show a word `secret set` does not take, which may be the
/// value, by one that shows no word (MG-REQ-1007.5).
fn hide_value(command: Command, error: CliError) -> CliError {
    match error {
        CliError::UnknownOption { .. } | CliError::UnexpectedArgument { .. }
            if command == Command::SecretSet =>
        {
            CliError::SecretArgument
        }
        error => error,
    }
}

/// Reads the arguments of `command`: every word of `args` but the `words` of its name.
fn arguments(command: Command, args: &[String], words: &[usize]) -> Result<Invocation, CliError> {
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
                return Err(CliError::RepeatedOption { option: spec.name });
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
    if let Some(missing) = command
        .arguments()
        .iter()
        .find(|spec| spec.required && !given.iter().any(|(name, _)| *name == spec.name))
    {
        return Err(CliError::MissingArgument {
            argument: missing.name,
            command: command.name(),
        });
    }
    let invocation = Invocation {
        command,
        verbosity: Verbosity::Normal,
        given,
    };
    exclusive(&invocation)?;
    crate::force_schema::check(&invocation)?;
    Ok(Invocation {
        verbosity: verbosity(invocation.flag(QUIET), invocation.flag(VERBOSE))?,
        ..invocation
    })
}

/// Finds the command: the first word, or the first two for `new model` and `add source`.
/// Returns it with the positions of its words.
fn find_command(args: &[String]) -> Result<(Command, Vec<usize>), CliError> {
    let Some(first) = args.iter().position(|argument| !argument.starts_with('-')) else {
        if let Some(unknown) = args
            .iter()
            .find(|argument| !GLOBAL.contains(&argument.as_str()))
        {
            return Err(CliError::UnknownOption {
                given: unknown.clone(),
                closest: closest(unknown, &GLOBAL),
            });
        }
        return Err(CliError::MissingCommand {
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
    let two = second.and_then(|second| commands::lookup(&format!("{word} {second}")));
    let one = commands::lookup(word);
    // `audit verify` stays a command; with `--at` it audits a table named `verify`
    // (MG-REQ-1123.1). A second word after `schedule` names its subcommand (MG-REQ-0750).
    let at = args.iter().any(|argument| {
        argument == crate::audit_at::AT
            || argument.starts_with(&format!("{}=", crate::audit_at::AT))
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
    Err(CliError::UnknownCommand {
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

/// Reads the option or flag `argument` of `command`, taking the value of an option from
/// `rest` when it is not written after `=`.
fn dashed<'a>(
    command: Command,
    argument: &str,
    rest: &mut impl Iterator<Item = &'a String>,
) -> Result<(&'static Argument, String), CliError> {
    let (name, inline) = match argument.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (argument, None),
    };
    let dashed: Vec<&'static str> = command
        .arguments()
        .iter()
        .filter(|spec| spec.kind != Kind::Positional)
        .map(|spec| spec.name)
        .collect();
    let unknown = || CliError::UnknownOption {
        given: argument.to_owned(),
        closest: closest(argument, &dashed),
    };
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
            .ok_or(CliError::MissingValue { option: spec.name }),
    }
}

/// Gives each positional word to the positional arguments of `command`, in order. The words
/// after `schema` form one command name, such as `new model`.
fn assign(
    command: Command,
    mut words: Vec<String>,
) -> Result<Vec<(&'static Argument, String)>, CliError> {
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
            None => Err(CliError::UnexpectedArgument {
                given: word,
                command: command.name(),
            }),
        })
        .collect()
}

/// Fails when `value` is not one of the values the argument `name` allows.
fn check_value(command: Command, name: &str, value: &str) -> Result<(), CliError> {
    let Some(spec) = command.arguments().iter().find(|spec| spec.name == name) else {
        return Ok(());
    };
    crate::limits::check(spec.name, value)?;
    if spec.name == TIMEOUT && mergus_project::parse_wall_time(value).is_none() {
        return Err(CliError::InvalidLimit {
            option: spec.name,
            given: value.to_owned(),
        });
    }
    if spec.name == crate::audit_at::AT && crate::audit_at::instant(value).is_none() {
        return Err(CliError::InvalidLimit {
            option: spec.name,
            given: value.to_owned(),
        });
    }
    if spec.values.is_empty() || spec.values.contains(&value) {
        return Ok(());
    }
    Err(CliError::InvalidValue {
        argument: spec.name,
        given: value.to_owned(),
        closest: closest(value, spec.values),
    })
}

/// Fails when two arguments that exclude each other are given, `schema` has neither a
/// command name nor `--all`, `lineage` has neither `--upstream` nor `--downstream`
/// (MG-REQ-1122.1), or `run status` has `--timeout` without `--wait` (MG-REQ-1316.6).
fn exclusive(invocation: &Invocation) -> Result<(), CliError> {
    let pairs: &[(&'static str, &'static str)] = match invocation.command {
        Command::Ls => &commands::LISTED_ALONE,
        Command::NewModel => &[("--sql", "--py")],
        Command::Lineage => &[(crate::lineage::UPSTREAM, crate::lineage::DOWNSTREAM)],
        Command::Schema => &[("--all", "command")],
        // MG-REQ-1554.3: version control restores the project's files.
        Command::Migrate => &[(commands::FILES, commands::RESTORE)],
        _ => &[],
    };
    for (first, second) in pairs {
        if invocation.flag(first) && invocation.flag(second) {
            return Err(CliError::ConflictingOptions { first, second });
        }
    }
    if invocation.command == Command::Lineage
        && !invocation.flag(crate::lineage::UPSTREAM)
        && !invocation.flag(crate::lineage::DOWNSTREAM)
    {
        return Err(CliError::MissingArgument {
            argument: crate::lineage::UPSTREAM,
            command: invocation.command.name(),
        });
    }
    // MG-REQ-1316.6: `--timeout` is a duration to wait, so it needs `--wait`.
    if invocation.command == Command::RunStatus
        && invocation.flag(TIMEOUT)
        && !invocation.flag(WAIT)
    {
        return Err(CliError::MissingArgument {
            argument: WAIT,
            command: invocation.command.name(),
        });
    }
    if invocation.command == Command::Schema
        && !invocation.flag("--all")
        && !invocation.flag("command")
    {
        return Err(CliError::MissingArgument {
            argument: "command",
            command: invocation.command.name(),
        });
    }
    Ok(())
}

/// The verbosity of `--quiet` and `--verbose`, which exclude each other (MG-REQ-1347.4).
fn verbosity(quiet: bool, verbose: bool) -> Result<Verbosity, CliError> {
    match (quiet, verbose) {
        (true, true) => Err(CliError::ConflictingOptions {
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

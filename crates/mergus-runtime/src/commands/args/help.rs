//! `--help`: what the binary, or one of its commands, accepts, as the table of
//! [`crate::commands::table`] says (MG-REQ-1356).

use std::fmt::Write as _;

use super::{find_command, global};
use crate::commands::name::PRODUCT;
use crate::commands::table::{ALL, Argument, Command, Kind, Type};

/// The flags that ask for the help.
const HELP: [&str; 2] = ["--help", "-h"];

/// The help `args` ask for: that of their command, or the list of the commands when they name
/// none or only the first word of some; `None` when they ask for no help, or name an unknown
/// command, which is an error.
pub(crate) fn help(args: &[String]) -> Option<String> {
    let is_help = |argument: &String| HELP.contains(&argument.as_str());
    if !args.iter().any(is_help) {
        return None;
    }
    let rest: Vec<String> = args.iter().filter(|it| !is_help(it)).cloned().collect();
    let mut words = rest.iter().filter(|argument| !argument.starts_with('-'));
    let (word, second) = (words.next(), words.next());
    // `run status` needs the id of a run to be one, which nobody has yet.
    let two = word
        .zip(second)
        .and_then(|(word, second)| Command::named(&format!("{word} {second}")));
    if let Some(command) = two.or_else(|| find_command(&rest).ok().map(|(command, _)| command)) {
        return Some(of_command(command));
    }
    let named = |command: &&Command| {
        word.is_none_or(|word| command.name().split(' ').next() == Some(word.as_str()))
    };
    let commands: Vec<&Command> = ALL.iter().filter(named).collect();
    (!commands.is_empty()).then(|| of_all(&commands))
}

/// One line per command of `commands`, with what it does.
fn of_all(commands: &[&Command]) -> String {
    let rows = commands
        .iter()
        .map(|command| (command.name().to_owned(), command.summary().to_owned()))
        .collect();
    format!(
        "Usage: {PRODUCT} <command> [<arguments>]\n\nCommands:\n{}\nRun `{PRODUCT} <command> \
         --help` for the arguments of one, or `{PRODUCT} {}` for the version.\n",
        table(rows),
        global::VERSION
    )
}

/// The usage of `command`, what it does, and one line per argument.
fn of_command(command: Command) -> String {
    let mut usage = format!("{PRODUCT} {}", command.name());
    let (mut words, mut options) = (Vec::new(), Vec::new());
    for argument in command.arguments() {
        let row = (written(argument), meaning(command, argument));
        if argument.kind == Kind::Positional {
            // Writing to a `String` cannot fail.
            let _ = match argument.required {
                true => write!(usage, " {}", row.0),
                false => write!(usage, " [{}]", row.0),
            };
            words.push(row);
        } else {
            if argument.required {
                let _ = write!(usage, " {}", row.0);
            }
            options.push(row);
        }
    }
    let mut text = format!("Usage: {usage} [<options>]\n\n{}\n", command.summary());
    if !words.is_empty() {
        let _ = write!(text, "\nArguments:\n{}", table(words));
    }
    let _ = write!(text, "\nOptions:\n{}", table(options));
    text
}

/// `argument` as it is typed.
fn written(argument: &Argument) -> String {
    let name = argument.name;
    match argument.kind {
        Kind::Positional if argument.repeatable => format!("<{name}>..."),
        Kind::Positional => format!("<{name}>"),
        Kind::Flag => name.to_owned(),
        Kind::Option if argument.values.is_empty() => {
            format!("{name} <{}>", value_of(argument.r#type))
        }
        Kind::Option => format!("{name} <{}>", argument.values.join("|")),
    }
}

/// What `argument` is for, with its default and whether it is required.
fn meaning(command: Command, argument: &Argument) -> String {
    let mut text = command.purpose(argument.name).to_owned();
    if argument.required {
        text.push_str(" Required.");
    }
    if let Some(default) = argument.default {
        let _ = write!(text, " Default: `{default}`.");
    }
    text
}

/// `rows` in two columns, one line each.
fn table(rows: Vec<(String, String)>) -> String {
    let width = rows.iter().map(|(name, _)| name.chars().count()).max();
    let width = width.unwrap_or_default();
    let mut text = String::new();
    for (name, meaning) in rows {
        let _ = writeln!(text, "  {name:<width$}  {meaning}");
    }
    text
}

/// What the value of an argument of `r#type` is called.
fn value_of(r#type: Type) -> &'static str {
    match r#type {
        Type::Integer => "number",
        Type::Selection => "selection",
        Type::String | Type::Boolean => "value",
    }
}

#[cfg(test)]
mod tests {
    use super::{ALL, help};

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    /// An argument added to the table of the commands has its line here too.
    #[test]
    fn every_argument_of_every_command_says_what_it_is_for() {
        for command in ALL {
            for argument in command.arguments() {
                let purpose = command.purpose(argument.name);
                assert!(purpose.ends_with('.'), "{command:?} {}", argument.name);
            }
        }
    }

    /// The whole help, as a person reads it: a change of its text is reviewed in its snapshot.
    #[test]
    fn mg_req_1356_the_help_of_every_command() {
        let mut whole = help(&args(&["--help"])).unwrap();
        for command in ALL {
            let mut words: Vec<&str> = command.name().split(' ').collect();
            words.push("--help");
            whole.push_str("\n----\n");
            whole.push_str(&help(&args(&words)).unwrap());
        }
        insta::assert_snapshot!(whole);
    }

    #[test]
    fn the_help_is_of_the_command_the_words_name() {
        assert_eq!(help(&args(&["run"])), None);
        assert_eq!(help(&args(&["nothing", "--help"])), None);
        let starts = |words: &[&str], start: &str| {
            let text = help(&args(words)).unwrap();
            assert!(text.starts_with(start), "{text}");
        };
        starts(&["--help"], "Usage: mergus <command>");
        starts(&["-h", "--json"], "Usage: mergus <command>");
        starts(
            &["run", "--help"],
            "Usage: mergus run [<selection>...] [<options>]\n",
        );
        starts(
            &["--help", "audit", "verify"],
            "Usage: mergus audit verify [",
        );
        starts(&["run", "status", "-h"], "Usage: mergus run status <");
        starts(
            &["add", "source", "-h"],
            "Usage: mergus add source <name> [",
        );
        starts(
            &["backfill", "--help"],
            "Usage: mergus backfill <model> --from <value> [<options>]\n",
        );
        // Only the first word of some commands: those.
        let python = help(&args(&["python", "--help"])).unwrap();
        assert!(python.contains("  python install  "), "{python}");
        assert!(!python.contains("validate"), "{python}");
        let init = help(&args(&["init", "--help"])).unwrap();
        assert!(init.contains("--profile <local>"), "{init}");
        assert!(init.contains(" Default: `gold`."), "{init}");
    }
}

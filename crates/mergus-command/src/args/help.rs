//! `--help`: what the binary, or one of its commands, accepts, as the table of
//! [`crate::table`] says (MG-REQ-1356).

use super::{find_command, global, words};
use crate::table::{ALL, Argument, Command, Kind, Type};
use mergus_contracts::names::BINARY as PRODUCT;
use mergus_contracts::{Language, Text, Value, text};

/// The flags that ask for the help.
const HELP: [&str; 2] = ["--help", "-h"];

/// What `--help` shows: the usage of a command, or the list of some commands.
///
/// # Examples
///
/// ```
/// use mergus_command::help;
/// use mergus_contracts::Language;
///
/// let asked = help(&["run", "--help"].map(str::to_owned)).unwrap();
/// assert!(asked.render(Language::English).starts_with("Usage: mergus run"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Help(Asked);

/// What a help is of.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    /// One command.
    One(Command),
    /// These commands.
    Some(Vec<Command>),
}

/// The help `args` ask for: that of their command, or the list of the commands when they name
/// none or only the first word of some; `None` when they ask for no help, or name an unknown
/// command, which is an error.
pub fn help(args: &[String]) -> Option<Help> {
    let is_help = |argument: &String| HELP.contains(&argument.as_str());
    if !args.iter().any(is_help) {
        return None;
    }
    let rest: Vec<String> = args.iter().filter(|it| !is_help(it)).cloned().collect();
    let mut words = words(&rest).map(|(_, word)| word);
    let (word, second) = (words.next(), words.next());
    // `run status` needs the id of a run to be one, which nobody has yet.
    let two = word
        .zip(second)
        .and_then(|(word, second)| Command::named(&format!("{word} {second}")));
    if let Some(command) = two.or_else(|| find_command(&rest).ok().map(|(command, _)| command)) {
        return Some(Help(Asked::One(command)));
    }
    let named = |command: &Command| {
        word.is_none_or(|word| command.name().split(' ').next() == Some(word.as_str()))
    };
    let commands: Vec<Command> = ALL.into_iter().filter(named).collect();
    (!commands.is_empty()).then_some(Help(Asked::Some(commands)))
}

impl Help {
    /// The help in `language`, with its line ending (MG-REQ-1319).
    #[must_use]
    pub fn render(&self, language: Language) -> String {
        match &self.0 {
            Asked::One(command) => of_command(*command, language),
            Asked::Some(commands) => of_all(commands, language),
        }
    }
}

/// One line per command of `commands`, with what it does.
fn of_all(commands: &[Command], language: Language) -> String {
    let rows = commands
        .iter()
        .map(|command| (Text::verbatim(command.name()), command.summary()))
        .collect();
    let all = text!(
        "command-help-all",
        product = PRODUCT,
        commands = table(rows, language),
        version = global::VERSION
    );
    all.render(language) + "\n"
}

/// The usage of `command`, what it does, and one line per argument.
fn of_command(command: Command, language: Language) -> String {
    let mut usage = vec![Text::verbatim(format!("{PRODUCT} {}", command.name()))];
    let (mut words, mut options) = (Vec::new(), Vec::new());
    for argument in command.arguments() {
        let row = (written(argument), meaning(command, argument));
        if argument.kind == Kind::Positional {
            usage.push(if argument.required {
                row.0.clone()
            } else {
                text!("command-help-optional", argument = &row.0)
            });
            words.push(row);
        } else {
            if argument.required {
                usage.push(row.0.clone());
            }
            options.push(row);
        }
    }
    let usage = Value::Listed(usage, " ");
    let (summary, options) = (command.summary(), table(options, language));
    let help = if words.is_empty() {
        text!("command-help-one", usage, summary, options)
    } else {
        let arguments = table(words, language);
        text!(
            "command-help-with-arguments",
            usage,
            summary,
            arguments,
            options
        )
    };
    help.render(language) + "\n"
}

/// `argument` as it is typed.
fn written(argument: &Argument) -> Text {
    let name = argument.name;
    match argument.kind {
        Kind::Positional if argument.repeatable => Text::verbatim(format!("<{name}>...")),
        Kind::Positional => Text::verbatim(format!("<{name}>")),
        Kind::Flag => Text::verbatim(name),
        Kind::Option if argument.values.is_empty() => {
            text!(
                "command-help-option",
                name,
                value = value_of(argument.r#type)
            )
        }
        Kind::Option => Text::verbatim(format!("{name} <{}>", argument.values.join("|"))),
    }
}

/// What `argument` is for, with its default and whether it is required.
fn meaning(command: Command, argument: &Argument) -> Text {
    let mut meaning = command.purpose(argument.name);
    if argument.required {
        meaning = text!("command-help-required", purpose = meaning);
    }
    if let Some(default) = argument.default {
        meaning = text!("command-help-default", purpose = meaning, default);
    }
    meaning
}

/// `rows` in two columns, one line each, without the last line ending.
fn table(rows: Vec<(Text, Text)>, language: Language) -> String {
    let rows: Vec<(String, String)> = rows
        .iter()
        .map(|(name, meaning)| (name.render(language), meaning.render(language)))
        .collect();
    let width = rows.iter().map(|(name, _)| name.chars().count()).max();
    let width = width.unwrap_or_default();
    let rows = rows
        .iter()
        .map(|(name, meaning)| format!("  {name:<width$}  {meaning}"));
    rows.collect::<Vec<_>>().join("\n")
}

/// What the value of an argument of `r#type` is called.
fn value_of(r#type: Type) -> Text {
    Text::new(match r#type {
        Type::Integer => "command-value-number",
        Type::Selection => "command-value-selection",
        Type::String | Type::Boolean => "command-value-text",
    })
}

#[cfg(test)]
mod tests {
    use mergus_contracts::Language;

    use super::ALL;

    /// The help `args` ask for, in English.
    fn help(args: &[String]) -> Option<String> {
        super::help(args).map(|help| help.render(Language::English))
    }

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    /// An argument added to the table of the commands has its line here too.
    #[test]
    fn every_argument_of_every_command_says_what_it_is_for() {
        for command in ALL {
            for argument in command.arguments() {
                let purpose = command.purpose(argument.name).to_string();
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
        assert!(init.contains("--catalog-secret <value>"), "{init}");
        let catalog = help(&args(&["catalog", "move", "--help"])).unwrap();
        assert!(catalog.contains("--to <postgres|sqlite>"), "{catalog}");
    }
}

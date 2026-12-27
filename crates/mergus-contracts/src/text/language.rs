//! The languages of the messages, and the message files of each (MG-REQ-1318, MG-REQ-1319).

use std::sync::{Mutex, OnceLock, PoisonError};

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource};

/// Each part with its message files `locales/<language>/<part>.ftl`, in the order of
/// [`Language`] (MG-REQ-1318.1).
macro_rules! files {
    ($($part:literal),* $(,)?) => {
        [$((
            $part,
            [
                include_str!(concat!("../../../../locales/en/", $part, ".ftl")),
                include_str!(concat!("../../../../locales/es/", $part, ".ftl")),
            ],
        )),*]
    };
}

/// The parts, whose names start the keys of their messages.
const FILES: [(&str, [&str; 2]); 25] = files![
    "adapter",
    "adapter-ducklake",
    "catalog",
    "cli",
    "command",
    "confinement",
    "contracts",
    "cycle",
    "engine-duckdb",
    "engine-polars",
    "http",
    "load",
    "menura",
    "ops",
    "plan",
    "ports",
    "project",
    "publish",
    "quality",
    "runtime",
    "schedule",
    "security",
    "source",
    "terms",
    "upkeep",
];

/// The language a person reads (MG-REQ-1319). Programs read English unless they ask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    /// English, the source of every message.
    #[default]
    English,
    /// Spanish.
    Spanish,
}

impl Language {
    /// The language `code` names: exactly `en` or `es` (MG-REQ-1319.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::Language;
    ///
    /// assert_eq!(Language::of_code("es"), Some(Language::Spanish));
    /// assert_eq!(Language::of_code("es_PE"), None);
    /// ```
    #[must_use]
    pub fn of_code(code: &str) -> Option<Self> {
        match code {
            "en" => Some(Self::English),
            "es" => Some(Self::Spanish),
            _ => None,
        }
    }

    /// The language of a value of the system, such as `es_PE.UTF-8`: Spanish for `es` alone
    /// or before `_`, `-`, `.` or `@`, English for any other (MG-REQ-1319.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::Language;
    ///
    /// assert_eq!(Language::of_system("es-ES"), Language::Spanish);
    /// assert_eq!(Language::of_system("est_EE"), Language::English);
    /// ```
    #[must_use]
    pub fn of_system(value: &str) -> Self {
        match value.strip_prefix("es") {
            Some(rest) if rest.is_empty() || rest.starts_with(['_', '-', '.', '@']) => {
                Self::Spanish
            }
            _ => Self::English,
        }
    }
}

/// The part whose terms and messages every other part may refer to.
const SHARED: &str = "terms";

/// The messages of a part in a language that Fluent has read.
type Messages = FluentBundle<FluentResource>;

/// The messages of a part in a language.
struct Part {
    /// Each message with its key, as its file writes it.
    entries: Vec<(&'static str, &'static str)>,
    /// Those with variables, each read the first time it is shown: a command shows few.
    read: Mutex<Messages>,
}

/// The message of `key` in `language` with the variables that `arguments` gives, which is
/// asked only for a message that may have some. `None` when no part has the key.
pub(super) fn message<'a>(
    language: Language,
    key: &str,
    arguments: impl FnOnce() -> FluentArgs<'a>,
) -> Option<String> {
    static PARTS: [[OnceLock<Part>; FILES.len()]; 2] =
        [const { [const { OnceLock::new() }; FILES.len()] }; 2];
    let named = |(part, _): &(&str, _)| {
        key.as_bytes().get(part.len()) == Some(&b'-') && key.starts_with(part)
    };
    // `adapter-ducklake` is another part than `adapter`.
    let (index, (_, files)) = FILES
        .iter()
        .enumerate()
        .filter(|(_, file)| named(file))
        .max_by_key(|(_, (part, _))| part.len())?;
    let (language, code) = match language {
        Language::English => (0, "en"),
        Language::Spanish => (1, "es"),
    };
    let file = files.get(language).copied()?;
    let part = PARTS.get(language)?.get(index)?.get_or_init(|| Part {
        entries: entries(file),
        read: Mutex::new(empty(code)),
    });
    let (_, entry) = part.entries.iter().find(|(name, _)| *name == key)?;
    if let Some(value) = plain(entry) {
        return Some(value.to_owned());
    }
    // The variables may be messages of this part, so they are rendered before it is locked.
    let arguments = arguments();
    let mut read = part.read.lock().unwrap_or_else(PoisonError::into_inner);
    if !read.has_message(key) {
        if refers(entry) {
            let shared = FILES.iter().find(|(name, _)| *name == SHARED);
            let shared = shared.and_then(|(_, files)| files.get(language));
            shared.into_iter().for_each(|file| add(&mut read, file));
            add(&mut read, file);
        } else {
            add(&mut read, entry);
        }
    }
    let pattern = read.get_message(key)?.value()?;
    // A missing variable is left as `{$name}` in the sentence; `messages` prevents it.
    let mut problems = Vec::new();
    let said = read.format_pattern(pattern, Some(&arguments), &mut problems);
    Some(said.into_owned())
}

/// The messages and the terms of `file`, each with its key: one starts at each line that is
/// neither indented, empty nor a comment, and ends before the next one or a comment.
fn entries(file: &'static str) -> Vec<(&'static str, &'static str)> {
    let mut entries = Vec::new();
    let (mut start, mut at) = (None, 0);
    // A comment after the last line ends its message.
    for line in file.split_inclusive('\n').chain(["#"]) {
        let first = line.as_bytes().first();
        if first.is_some_and(|first| !first.is_ascii_whitespace()) {
            let entry = start.and_then(|start| file.get(start..at));
            if let Some((key, _)) = entry.and_then(|entry| entry.split_once('=')) {
                entries.push((key.trim_end(), entry.unwrap_or_default()));
            }
            start = (first != Some(&b'#')).then_some(at);
        }
        at += line.len();
    }
    entries
}

/// What `entry` says when that is one line without variables, which needs no Fluent.
fn plain(entry: &str) -> Option<&str> {
    let (_, value) = entry.split_once('=')?;
    let value = value.trim();
    let of_fluent = |byte| matches!(byte, b'{' | b'}' | b'\n');
    (!value.bytes().any(of_fluent)).then_some(value)
}

/// Whether `entry` may name another message or a term: a `{` before what is neither a
/// variable nor a text.
fn refers(entry: &str) -> bool {
    entry
        .split('{')
        .skip(1)
        .any(|inside| !inside.trim_start().starts_with(['$', '"']))
}

/// No message yet, in the language `code`.
fn empty(code: &str) -> Messages {
    let mut bundle = FluentBundle::new_concurrent(vec![code.parse().unwrap_or_default()]);
    // The pages and the terminal hold no right-to-left text to isolate a variable from.
    bundle.set_use_isolating(false);
    bundle
}

/// Adds the messages of `file` to `read`. The check `messages` fails on a file that does not
/// parse, so what does parse of it is what is kept.
fn add(read: &mut Messages, file: &str) {
    let resource = FluentResource::try_new(file.to_owned()).unwrap_or_else(|(partial, _)| partial);
    read.add_resource_overriding(resource);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each message is what Fluent says when it reads the whole files, however it is written.
    #[test]
    fn mg_req_1318_2_every_message_is_what_fluent_says() {
        for (index, language) in [Language::English, Language::Spanish]
            .into_iter()
            .enumerate()
        {
            let mut whole = empty(["en", "es"][index]);
            for (_, files) in &FILES {
                add(&mut whole, files[index]);
            }
            for (_, files) in &FILES {
                for (key, _) in entries(files[index]) {
                    let Some(expected) = whole.get_message(key) else {
                        assert!(key.starts_with('-'), "{key}");
                        continue;
                    };
                    let arguments = || FluentArgs::from_iter([("count", 1)]);
                    let pattern = expected.value().unwrap();
                    let expected = whole.format_pattern(pattern, Some(&arguments()), &mut vec![]);
                    let said = message(language, key, arguments);
                    assert_eq!(said.as_deref(), Some(&*expected), "{key}");
                }
            }
        }
    }

    #[test]
    fn mg_req_1318_2_only_a_message_with_variables_needs_fluent() {
        let file = "# The first.\na-b = One = two \n\n# The second.\n-c = Three\n    .d = Four\n\
                    e =\n    Five\nf = { $g }\nh = { \"{\" }\ni = { a-b }\nj = {$g} { -c }\n";
        let entries = entries(file);
        let keys: Vec<&str> = entries.iter().map(|(key, _)| *key).collect();
        assert_eq!(keys, ["a-b", "-c", "e", "f", "h", "i", "j"]);
        let said: Vec<_> = entries.iter().map(|(_, entry)| plain(entry)).collect();
        let (one, five) = (Some("One = two"), Some("Five"));
        assert_eq!(said, [one, None, five, None, None, None, None]);
        let referring = entries.iter().filter(|(_, entry)| refers(entry));
        let referring: Vec<&str> = referring.map(|(key, _)| *key).collect();
        assert_eq!(referring, ["i", "j"]);
    }
}

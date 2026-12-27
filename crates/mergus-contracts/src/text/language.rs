//! The languages of the messages, and the message files of each (MG-REQ-1318, MG-REQ-1319).

use std::sync::OnceLock;

use fluent_bundle::FluentResource;
use fluent_bundle::concurrent::FluentBundle;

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

/// The messages of a part in a language.
type Messages = FluentBundle<FluentResource>;

/// The messages in `language` of the part that `key` names, which are read the first time one
/// of them is shown: a command shows those of few parts. `None` when no part has the key.
pub(super) fn bundle(language: Language, key: &str) -> Option<&'static Messages> {
    static READ: [[OnceLock<Messages>; FILES.len()]; 2] =
        [const { [const { OnceLock::new() }; FILES.len()] }; 2];
    let named = |(part, _): &(&str, _)| {
        key.strip_prefix(*part)
            .is_some_and(|rest| rest.starts_with('-'))
    };
    // `adapter-ducklake` is another part than `adapter`.
    let (index, (part, _)) = FILES
        .iter()
        .enumerate()
        .filter(|(_, file)| named(file))
        .max_by_key(|(_, (part, _))| part.len())?;
    let (language, code) = match language {
        Language::English => (0, "en"),
        Language::Spanish => (1, "es"),
    };
    let read = READ.get(language)?.get(index)?;
    Some(read.get_or_init(|| {
        let of_key = FILES
            .iter()
            .filter(|(name, _)| name == part || *name == SHARED);
        load(
            code,
            of_key.filter_map(|(_, files)| files.get(language).copied()),
        )
    }))
}

/// The bundle of the language `code` with the messages of `files`. The check `messages` fails
/// on a file that does not parse, so what does parse of it is what is kept.
fn load(code: &str, files: impl Iterator<Item = &'static str>) -> Messages {
    let language = code.parse().unwrap_or_default();
    let mut bundle = FluentBundle::new_concurrent(vec![language]);
    // The pages and the terminal hold no right-to-left text to isolate a variable from.
    bundle.set_use_isolating(false);
    for file in files {
        let resource =
            FluentResource::try_new(file.to_owned()).unwrap_or_else(|(partial, _)| partial);
        bundle.add_resource_overriding(resource);
    }
    bundle
}

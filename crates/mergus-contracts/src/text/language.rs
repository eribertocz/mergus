//! The languages of the messages, and the message files of each (MG-REQ-1318, MG-REQ-1319).

use std::sync::LazyLock;

use fluent_bundle::FluentResource;
use fluent_bundle::concurrent::FluentBundle;

/// The message files `locales/<language>/<part>.ftl` of each part, in every language
/// (MG-REQ-1318.1).
macro_rules! files {
    ($($part:literal),* $(,)?) => {
        [
            &[$(include_str!(concat!("../../../../locales/en/", $part, ".ftl"))),*],
            &[$(include_str!(concat!("../../../../locales/es/", $part, ".ftl"))),*],
        ]
    };
}

/// The message files of each language, in the order of [`Language`].
const FILES: [&[&str]; 2] = files![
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

/// The messages of `language`.
pub(super) fn bundle(language: Language) -> &'static FluentBundle<FluentResource> {
    static ENGLISH: LazyLock<FluentBundle<FluentResource>> = LazyLock::new(|| load("en", FILES[0]));
    static SPANISH: LazyLock<FluentBundle<FluentResource>> = LazyLock::new(|| load("es", FILES[1]));
    match language {
        Language::English => &ENGLISH,
        Language::Spanish => &SPANISH,
    }
}

/// The bundle of the language `code` with the messages of `files`. The check `messages` fails
/// on a file that does not parse, so what does parse of it is what is kept.
fn load(code: &str, files: &[&str]) -> FluentBundle<FluentResource> {
    let language = code.parse().unwrap_or_default();
    let mut bundle = FluentBundle::new_concurrent(vec![language]);
    // The pages and the terminal hold no right-to-left text to isolate a variable from.
    bundle.set_use_isolating(false);
    for file in files {
        let resource =
            FluentResource::try_new((*file).to_owned()).unwrap_or_else(|(partial, _)| partial);
        bundle.add_resource_overriding(resource);
    }
    bundle
}

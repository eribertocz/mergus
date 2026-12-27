//! What Mergus shows to a person: a message key and named variables, turned into a sentence by
//! the message files of `locales/` (MG-REQ-1318).

use std::fmt;
use std::sync::LazyLock;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};

/// The message files of each language, English first (MG-REQ-1318.1).
const FILES: [(&[&str], &str); 2] = [
    (
        &[
            include_str!("../../../locales/en/command.ftl"),
            include_str!("../../../locales/en/schedule.ftl"),
            include_str!("../../../locales/en/security.ftl"),
            include_str!("../../../locales/en/upkeep.ftl"),
        ],
        "en",
    ),
    (
        &[
            include_str!("../../../locales/es/command.ftl"),
            include_str!("../../../locales/es/schedule.ftl"),
            include_str!("../../../locales/es/security.ftl"),
            include_str!("../../../locales/es/upkeep.ftl"),
        ],
        "es",
    ),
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

/// The value of one variable of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// A value the user wrote, or a name, shown as it is (MG-REQ-1320.3).
    Verbatim(String),
    /// A number, which Fluent formats and selects plurals by.
    Number(i64),
    /// A message of its own, rendered in the same language.
    Message(Box<Text>),
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::Verbatim(value.to_owned())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::Verbatim(value)
    }
}

impl From<&String> for Value {
    fn from(value: &String) -> Self {
        Self::Verbatim(value.clone())
    }
}

impl From<usize> for Value {
    fn from(value: usize) -> Self {
        Self::Number(i64::try_from(value).unwrap_or(i64::MAX))
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Self::Number(value)
    }
}

impl From<Text> for Value {
    fn from(value: Text) -> Self {
        Self::Message(Box::new(value))
    }
}

/// One text for a person, not yet in any language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    key: &'static str,
    variables: Vec<(&'static str, Value)>,
}

impl Text {
    /// The message `key` of a message file.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::{Language, Text};
    ///
    /// // A key that no file holds is shown as it is.
    /// assert_eq!(Text::new("no-such-key").render(Language::Spanish), "no-such-key");
    /// ```
    #[must_use]
    pub fn new(key: &'static str) -> Self {
        Self {
            key,
            variables: Vec::new(),
        }
    }

    /// The same message with the variable `name` set to `value`.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::Text;
    ///
    /// let missing = Text::new("command-missing-value").with("option", "--env");
    /// assert_eq!(missing.to_string(), "option `--env` needs a value");
    /// ```
    #[must_use]
    pub fn with(mut self, name: &'static str, value: impl Into<Value>) -> Self {
        self.variables.push((name, value.into()));
        self
    }

    /// The sentence in `language`; a message that language lacks is shown in English
    /// (MG-REQ-1319.4).
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::{Language, Text};
    ///
    /// let missing = Text::new("command-missing-value").with("option", "--env");
    /// assert_ne!(missing.render(Language::Spanish), missing.render(Language::English));
    /// ```
    #[must_use]
    pub fn render(&self, language: Language) -> String {
        let chosen = bundle(language);
        let found = chosen
            .get_message(self.key)
            .and_then(|message| message.value())
            .map(|pattern| (chosen, pattern));
        let found = found.or_else(|| {
            let english = bundle(Language::English);
            let pattern = english.get_message(self.key)?.value()?;
            Some((english, pattern))
        });
        let Some((bundle, pattern)) = found else {
            return self.key.to_owned();
        };
        let mut arguments = FluentArgs::new();
        for (name, value) in &self.variables {
            let value: FluentValue<'_> = match value {
                Value::Verbatim(text) => FluentValue::from(text.as_str()),
                Value::Number(number) => FluentValue::from(*number),
                Value::Message(text) => FluentValue::from(text.render(language)),
            };
            arguments.set(*name, value);
        }
        // A missing variable is left as `{$name}` in the sentence; `messages` prevents it.
        let mut problems = Vec::new();
        bundle
            .format_pattern(pattern, Some(&arguments), &mut problems)
            .into_owned()
    }
}

/// English, which logs, stored records and alerts hold (MG-REQ-1320.2).
impl fmt::Display for Text {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.render(Language::English))
    }
}

/// The messages of `language`.
fn bundle(language: Language) -> &'static FluentBundle<FluentResource> {
    static BUNDLES: LazyLock<[FluentBundle<FluentResource>; 2]> =
        LazyLock::new(|| FILES.map(|(files, code)| load(code, files)));
    match language {
        Language::English => &BUNDLES[0],
        Language::Spanish => &BUNDLES[1],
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

#[cfg(test)]
mod tests {
    use super::{Language, Text, Value};

    #[test]
    fn a_language_is_named_by_exactly_its_code() {
        assert_eq!(Language::of_code("en"), Some(Language::English));
        assert_eq!(Language::of_code("es"), Some(Language::Spanish));
        assert_eq!(Language::of_code("ES"), None);
    }

    #[test]
    fn a_value_of_the_system_gives_spanish_only_for_es() {
        for value in ["es", "es_PE", "es-ES", "es.UTF-8", "es@euro"] {
            assert_eq!(Language::of_system(value), Language::Spanish, "{value}");
        }
        for value in ["", "C", "en_US", "est_EE", "ES"] {
            assert_eq!(Language::of_system(value), Language::English, "{value}");
        }
    }

    #[test]
    fn every_kind_of_value_keeps_what_it_was_given() {
        let written = Value::Verbatim("till".to_owned());
        assert_eq!(Value::from("till"), written);
        assert_eq!(Value::from("till".to_owned()), written);
        assert_eq!(Value::from(&"till".to_owned()), written);
        assert_eq!(Value::from(3_usize), Value::Number(3));
        assert_eq!(Value::from(usize::MAX), Value::Number(i64::MAX));
        assert_eq!(Value::from(-2_i64), Value::Number(-2));
        let nested = Text::new("command-secret-argument");
        assert_eq!(
            Value::from(nested.clone()),
            Value::Message(Box::new(nested))
        );
    }

    #[test]
    fn a_text_is_rendered_in_the_language_asked_and_shown_in_english() {
        let missing = Text::new("command-missing-value").with("option", "--env");
        let english = "option `--env` needs a value";
        assert_eq!(missing.render(Language::English), english);
        assert_eq!(missing.to_string(), english);
        let spanish = missing.render(Language::Spanish);
        assert!(
            spanish.contains("`--env`") && spanish != english,
            "{spanish}"
        );
    }

    #[test]
    fn numbers_and_messages_are_variables_too() {
        let reason = Text::new("command-invalid-reason").with("limit", 500_usize);
        assert!(reason.to_string().contains(" 500 "), "{reason}");
        let inner = Text::new("command-missing-value").with("option", "--env");
        let outer = Text::new("command-hint-remove").with("given", inner);
        let shown = outer.render(Language::English);
        assert_eq!(shown, "Remove `option `--env` needs a value`.");
    }

    #[test]
    fn a_key_that_no_file_holds_is_shown_as_it_is() {
        assert_eq!(
            Text::new("no-such-key").render(Language::Spanish),
            "no-such-key"
        );
    }
}

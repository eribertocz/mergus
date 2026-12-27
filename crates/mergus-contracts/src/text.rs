//! What Mergus shows to a person: a message key and named variables, turned into a sentence by
//! the message files of `locales/` (MG-REQ-1318).

use std::cmp::Ordering;
use std::fmt;
use std::path::Display;
use std::sync::LazyLock;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};

/// The message files `locales/<language>/<part>.ftl` of each part, in every language
/// (MG-REQ-1318.1).
macro_rules! files {
    ($($part:literal),* $(,)?) => {
        [
            &[$(include_str!(concat!("../../../locales/en/", $part, ".ftl"))),*],
            &[$(include_str!(concat!("../../../locales/es/", $part, ".ftl"))),*],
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

/// The value of one variable of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// A value the user wrote, a name, or what another program said, shown as it is
    /// (MG-REQ-1320.3).
    Verbatim(String),
    /// A number, which Fluent formats and selects plurals by.
    Number(i64),
    /// A message of its own, rendered in the same language.
    Message(Box<Text>),
    /// Messages of their own, one after another with a separator, such as a new line, between
    /// them.
    Listed(Vec<Text>, &'static str),
}

/// Values shown as they are.
macro_rules! verbatim {
    ($($kind:ty),*) => {
        $(impl From<$kind> for Value {
            fn from(value: $kind) -> Self {
                Self::Verbatim(value.to_string())
            }
        })*
    };
}

/// Numbers, which Fluent formats.
macro_rules! numbers {
    ($($kind:ty),*) => {
        $(impl From<$kind> for Value {
            fn from(value: $kind) -> Self {
                Self::Number(i64::try_from(value).unwrap_or(i64::MAX))
            }
        }
        impl From<&$kind> for Value {
            fn from(value: &$kind) -> Self {
                Self::from(*value)
            }
        })*
    };
}

verbatim!(
    &str,
    &&str,
    &String,
    &Box<str>,
    char,
    &char,
    Display<'_>,
    serde_json::Error
);
numbers!(u8, i32, u16, u32, u64, usize, i64);

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::Verbatim(value)
    }
}

impl From<Text> for Value {
    fn from(value: Text) -> Self {
        Self::Message(Box::new(value))
    }
}

impl From<&Text> for Value {
    fn from(value: &Text) -> Self {
        Self::from(value.clone())
    }
}

/// Each text on its line.
impl From<Vec<Text>> for Value {
    fn from(value: Vec<Text>) -> Self {
        Self::Listed(value, "\n")
    }
}

/// The message of an error, or of anything else that tells itself.
impl<T: Told> From<&T> for Value {
    fn from(value: &T) -> Self {
        Self::from(value.text())
    }
}

/// The message of a crate that knows no [`Text`]: its key, and its variables by their names.
impl From<Untold> for Value {
    fn from(value: Untold) -> Self {
        Self::from(Text::from(value))
    }
}

impl Value {
    /// The value in `language`.
    fn render(&self, language: Language) -> FluentValue<'_> {
        match self {
            Self::Verbatim(text) => FluentValue::from(text.as_str()),
            Self::Number(number) => FluentValue::from(*number),
            Self::Message(text) => FluentValue::from(text.render(language)),
            Self::Listed(texts, between) => {
                let texts: Vec<String> = texts.iter().map(|text| text.render(language)).collect();
                FluentValue::from(texts.join(between))
            }
        }
    }
}

/// What tells itself to a person, such as an error.
pub trait Told {
    /// What happened, in no language yet.
    fn text(&self) -> Text;
}

impl<T: Told + ?Sized> Told for Box<T> {
    fn text(&self) -> Text {
        (**self).text()
    }
}

/// The message of a crate of layer 0, which knows no [`Text`]: its key, and its variables by
/// their names, such as what `mergus_ports::PortError::text` gives.
pub type Untold = (&'static str, Vec<(&'static str, Value)>);

/// Shows each of the types, which are [`Told`], in English: what logs, stored records and
/// alerts hold (MG-REQ-1320.2).
#[macro_export]
macro_rules! displayed {
    ($($kind:ty),+ $(,)?) => {
        $(impl ::std::fmt::Display for $kind {
            fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                ::std::fmt::Display::fmt(&$crate::Told::text(self), formatter)
            }
        })+
    };
}

/// The [`Text`] of the message of a key, with its variables: `name = value`, or `name` alone
/// for the variable of that name.
///
/// # Examples
///
/// ```
/// use mergus_contracts::text;
///
/// let given = "rnu";
/// assert_eq!(
///     text!("command-unknown-command", given, closest = "run").to_string(),
///     "unknown command `rnu`; did you mean `run`?"
/// );
/// ```
#[macro_export]
macro_rules! text {
    (@value $name:ident) => { $name };
    (@value $name:ident $value:expr) => { $value };
    ($key:expr $(, $name:ident $(= $value:expr)?)* $(,)?) => {
        $crate::Text::new($key)$(.with(stringify!($name), $crate::text!(@value $name $($value)?)))*
    };
}

/// A message that a record holds in English: its key and the names of its variables.
pub type Recorded = (&'static str, &'static [&'static str]);

/// What surrounds the name of a variable in a message where [`Text::recorded`] looks for it.
const MARK: char = '\u{1}';

/// One text for a person, not yet in any language.
#[derive(Clone)]
pub struct Text(Said);

/// What a [`Text`] says.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Said {
    /// The message of a key, with its variables.
    Message {
        key: &'static str,
        variables: Vec<(&'static str, Value)>,
    },
    /// What the user wrote or another program said.
    Verbatim(String),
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
        Self(Said::Message {
            key,
            variables: Vec::new(),
        })
    }

    /// The same text with `rewrite` applied to every value shown as it is, such as to hide a
    /// connection another program named. It gets the name of the variable of the value, empty
    /// for a whole text shown as it is.
    #[must_use]
    pub fn rewritten(&self, rewrite: &dyn Fn(&str, &str) -> String) -> Self {
        match &self.0 {
            Said::Verbatim(text) => Self::verbatim(rewrite("", text)),
            Said::Message { key, variables } => {
                let value = |name: &str, value: &Value| match value {
                    Value::Verbatim(text) => Value::Verbatim(rewrite(name, text)),
                    Value::Message(text) => Value::Message(Box::new(text.rewritten(rewrite))),
                    Value::Listed(texts, separator) => Value::Listed(
                        texts.iter().map(|text| text.rewritten(rewrite)).collect(),
                        separator,
                    ),
                    Value::Number(_) => value.clone(),
                };
                let variables = variables.iter().map(|(name, it)| (*name, value(name, it)));
                Self(Said::Message {
                    key,
                    variables: variables.collect(),
                })
            }
        }
    }

    /// What the user wrote, what another program said, or what a record already holds: the
    /// same in every language (MG-REQ-1320.3).
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::{Language, Text};
    ///
    /// let said = Text::verbatim("Parser Error: syntax error at end of input");
    /// assert_eq!(said.render(Language::Spanish), said.render(Language::English));
    /// ```
    #[must_use]
    pub fn verbatim(text: impl Into<String>) -> Self {
        Self(Said::Verbatim(text.into()))
    }

    /// The same message with the variable `name` set to `value`; a verbatim text has none.
    #[must_use]
    pub fn with(mut self, name: &'static str, value: impl Into<Value>) -> Self {
        if let Said::Message { variables, .. } = &mut self.0 {
            variables.push((name, value.into()));
        }
        self
    }

    /// The same message with the closest name to the one it says does not exist, when there is
    /// one: what `terms-did-you-mean`, which the message refers to, shows (MG-REQ-0359).
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::text;
    ///
    /// let unknown = |closest| text!("cycle-unknown-model", given = "ordrs").suggesting(closest);
    /// assert_eq!(unknown(None).to_string(), "model `ordrs` does not exist");
    /// assert_eq!(
    ///     unknown(Some("orders")).to_string(),
    ///     "model `ordrs` does not exist; did you mean `orders`?"
    /// );
    /// ```
    #[must_use]
    pub fn suggesting(self, closest: Option<&str>) -> Self {
        self.with("suggested", if closest.is_some() { "yes" } else { "no" })
            .with("suggestion", closest.unwrap_or_default())
    }

    /// The message of `messages`, each a key and the names of its variables, whose English is
    /// `english`, the text a record holds (MG-REQ-1320.2), so that a person reads it in their
    /// language; `english` as it is when it is none of them.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::{Language, Recorded, Text};
    ///
    /// let messages: [Recorded; 1] = [("command-hint-use", &["closest"])];
    /// let read = Text::recorded("Use `run`.", &messages);
    /// assert_eq!(read.render(Language::Spanish), "Usa `run`.");
    /// let other = Text::recorded("Go on.", &messages);
    /// assert_eq!(other.render(Language::Spanish), "Go on.");
    /// ```
    #[must_use]
    pub fn recorded(english: &str, messages: &[Recorded]) -> Self {
        let read = |(key, names): &Recorded| {
            let marked = names.iter().fold(Self::new(key), |text, name| {
                text.with(name, format!("{MARK}{name}{MARK}"))
            });
            let marked = marked.to_string();
            let mut parts = marked.split(MARK);
            let mut rest = english.strip_prefix(parts.next()?)?;
            let mut text = Self::new(key);
            while let (Some(name), Some(after)) = (parts.next(), parts.next()) {
                let end = if after.is_empty() {
                    rest.len()
                } else {
                    rest.find(after)?
                };
                let name = names.iter().find(|known| **known == name)?;
                text = text.with(name, rest.get(..end)?);
                rest = rest.get(end + after.len()..)?;
            }
            rest.is_empty().then_some(text)
        };
        let found = messages.iter().find_map(read);
        found.unwrap_or_else(|| Self::verbatim(english))
    }

    /// The sentence in `language`; a message that language lacks is shown in English
    /// (MG-REQ-1319.4).
    #[must_use]
    pub fn render(&self, language: Language) -> String {
        let (key, variables) = match &self.0 {
            Said::Message { key, variables } => (*key, variables),
            Said::Verbatim(text) => return text.clone(),
        };
        let found = [language, Language::English].into_iter().find_map(|each| {
            let bundle = bundle(each);
            Some((bundle, bundle.get_message(key)?.value()?))
        });
        let Some((bundle, pattern)) = found else {
            return key.to_owned();
        };
        let mut arguments = FluentArgs::new();
        for (name, value) in variables {
            arguments.set(*name, value.render(language));
        }
        // A missing variable is left as `{$name}` in the sentence; `messages` prevents it.
        let mut problems = Vec::new();
        bundle
            .format_pattern(pattern, Some(&arguments), &mut problems)
            .into_owned()
    }
}

impl From<Untold> for Text {
    fn from((key, variables): Untold) -> Self {
        let mut text = Self::new(key);
        for (name, value) in variables {
            text = text.with(name, value);
        }
        text
    }
}

/// English, which logs, stored records and alerts hold (MG-REQ-1320.2).
impl fmt::Display for Text {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.render(Language::English))
    }
}

/// The English text in quotes, as a `String` shows itself.
impl fmt::Debug for Text {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.render(Language::English), formatter)
    }
}

/// Two texts are equal when a person reads the same in English, and their order is that of
/// their English, so that no result depends on the language.
impl PartialEq for Text {
    fn eq(&self, other: &Self) -> bool {
        self.to_string() == other.to_string()
    }
}

impl Eq for Text {}

impl PartialOrd for Text {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Text {
    fn cmp(&self, other: &Self) -> Ordering {
        self.to_string().cmp(&other.to_string())
    }
}

/// A text is equal to its English, which tests assert.
impl PartialEq<&str> for Text {
    fn eq(&self, english: &&str) -> bool {
        self.render(Language::English) == *english
    }
}

impl PartialEq<String> for Text {
    fn eq(&self, english: &String) -> bool {
        *self == english.as_str()
    }
}

/// A message can be the cause of an error of a trait that names none.
impl std::error::Error for Text {}

/// The messages of `language`.
fn bundle(language: Language) -> &'static FluentBundle<FluentResource> {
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

#[cfg(test)]
mod tests {
    use super::{Language, Text, Value};

    #[test]
    fn mg_req_1318_2_a_message_holds_its_variables_in_each_language() {
        let text = text!("command-hint-use", closest = "run");
        assert_eq!(text.to_string(), "Use `run`.");
        assert_eq!(text.render(Language::Spanish), "Usa `run`.");
        let given: Text = ("command-hint-use", vec![("closest", Value::from("run"))]).into();
        assert_eq!(given, text);
    }

    #[test]
    fn mg_req_1318_2_a_message_inside_another_is_in_its_language() {
        let inner = text!("command-hint-use", closest = "run");
        let outer = text!("schedule-start", detail = &inner);
        assert!(outer.render(Language::Spanish).ends_with(": Usa `run`."));
        let lines = Value::from(vec![inner.clone(), Text::verbatim("as it is")]);
        let outer = text!("schedule-start", detail = lines);
        assert!(outer.to_string().ends_with(": Use `run`.\nas it is"));
    }

    #[test]
    fn mg_req_1319_4_a_key_that_no_language_holds_is_shown() {
        assert_eq!(Text::new("none").render(Language::Spanish), "none");
        let said = Text::verbatim("said").with("name", 1_usize);
        assert_eq!(said, Text::verbatim("said"));
    }
}

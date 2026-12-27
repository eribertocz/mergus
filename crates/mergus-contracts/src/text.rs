//! What Mergus shows to a person: a message key and named variables, turned into a sentence by
//! the message files of `locales/` (MG-REQ-1318).

mod language;
mod value;

use std::cmp::Ordering;
use std::fmt;

use fluent_bundle::FluentArgs;

pub use language::Language;
use language::bundle;
pub use value::Value;

/// What tells itself to a person, such as an error.
///
/// # Examples
///
/// ```
/// use mergus_contracts::{Text, Told, text};
///
/// struct Unknown(&'static str);
///
/// impl Told for Unknown {
///     fn text(&self) -> Text {
///         text!("command-hint-use", closest = self.0)
///     }
/// }
///
/// assert_eq!(Unknown("run").text().to_string(), "Use `run`.");
/// ```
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
pub struct Text(Box<Said>);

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
        Self(Box::new(Said::Message {
            key,
            variables: Vec::new(),
        }))
    }

    /// The same text with `rewrite` applied to every value shown as it is, such as to hide a
    /// connection another program named. It gets the name of the variable of the value, empty
    /// for a whole text shown as it is.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::text;
    ///
    /// let text = text!("command-hint-use", closest = "hunter2");
    /// let hidden = text.rewritten(&|_, value| value.replace("hunter2", "***"));
    /// assert_eq!(hidden.to_string(), "Use `***`.");
    /// ```
    #[must_use]
    pub fn rewritten(&self, rewrite: &dyn Fn(&str, &str) -> String) -> Self {
        match &*self.0 {
            Said::Verbatim(text) => Self::verbatim(rewrite("", text)),
            Said::Message { key, variables } => {
                let value = |name: &str, value: &Value| match value {
                    Value::Verbatim(text) => Value::Verbatim(rewrite(name, text)),
                    Value::Message(text) => Value::Message(text.rewritten(rewrite)),
                    Value::Listed(texts, separator) => Value::Listed(
                        texts.iter().map(|text| text.rewritten(rewrite)).collect(),
                        separator,
                    ),
                    Value::Number(_) => value.clone(),
                };
                let variables = variables.iter().map(|(name, it)| (*name, value(name, it)));
                Self(Box::new(Said::Message {
                    key,
                    variables: variables.collect(),
                }))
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
        Self(Box::new(Said::Verbatim(text.into())))
    }

    /// The same message with the variable `name` set to `value`; a verbatim text has none.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::Text;
    ///
    /// let text = Text::new("command-hint-use").with("closest", "run");
    /// assert_eq!(text.to_string(), "Use `run`.");
    /// ```
    #[must_use]
    pub fn with(mut self, name: &'static str, value: impl Into<Value>) -> Self {
        if let Said::Message { variables, .. } = &mut *self.0 {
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
    /// let unknown = |closest| text!("project-unknown", name = "min").suggesting(closest);
    /// let said = "`--param`: `[parameters]` of `project.toml` declares no `min`";
    /// assert_eq!(unknown(None).to_string(), said);
    /// assert_eq!(
    ///     unknown(Some("min_id")).to_string(),
    ///     format!("{said}; did you mean `min_id`?")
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
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::{Language, text};
    ///
    /// let text = text!("command-hint-use", closest = "run");
    /// assert_eq!(text.render(Language::Spanish), "Usa `run`.");
    /// ```
    #[must_use]
    pub fn render(&self, language: Language) -> String {
        let (key, variables) = match &*self.0 {
            Said::Message { key, variables } => (*key, variables),
            Said::Verbatim(text) => return text.clone(),
        };
        let found = [language, Language::English].into_iter().find_map(|each| {
            let bundle = bundle(each, key)?;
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
        self.render(Language::English) == other.render(Language::English)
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
    fn mg_req_1318_1_the_longest_part_that_a_key_names_has_its_message() {
        let said = |text: Text| text.to_string();
        assert_eq!(said(text!("adapter-versioning")), "data versioning");
        let port = text!("adapter-ducklake-port", error = "no file");
        assert_eq!(said(port), "DuckLake storage failed: no file");
        // A key has a part and a name with `-` between them.
        assert_eq!(said(Text::new("adapterversioning")), "adapterversioning");
    }

    #[test]
    fn mg_req_1319_4_a_key_that_no_language_holds_is_shown() {
        assert_eq!(Text::new("none").render(Language::Spanish), "none");
        let said = Text::verbatim("said").with("name", 1_usize);
        assert_eq!(said, Text::verbatim("said"));
    }
}

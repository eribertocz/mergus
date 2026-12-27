//! The values of the variables of a message (MG-REQ-1318.2).

use std::path::Display;

use fluent_bundle::FluentValue;

use super::{Language, Text, Told, Untold};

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
    pub(super) fn render(&self, language: Language) -> FluentValue<'_> {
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

//! What a port says of a failure: the key of a message of `locales/` and its variables
//! (MG-REQ-1318). This crate knows no text of a person: a crate above turns it into one.

use std::{fmt, io};

/// A message without its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message(Box<Parts>);

/// The parts of a [`Message`].
#[derive(Clone, Debug, PartialEq, Eq)]
struct Parts {
    key: &'static str,
    variables: Vec<(&'static str, Said)>,
}

/// The value of a variable of a [`Message`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// A name, or what the operating system or a library says, shown as it is.
    Verbatim(String),
    /// A message of its own.
    Message(Message),
}

impl Message {
    /// The message `key` of a message file.
    #[must_use]
    pub fn new(key: &'static str) -> Self {
        Self(Box::new(Parts {
            key,
            variables: Vec::new(),
        }))
    }

    /// What a library or another program says of a failure, shown as it is.
    #[must_use]
    pub fn said(said: impl fmt::Display) -> Self {
        Self::new("ports-said").with("said", said.to_string())
    }

    /// The same message with the variable `name` set to `value`.
    #[must_use]
    pub fn with(mut self, name: &'static str, value: impl Into<Said>) -> Self {
        self.0.variables.push((name, value.into()));
        self
    }

    /// Returns the message as a text `T`, whose variables are `V`: `mergus_contracts::Text`,
    /// which holds the texts of the keys, and which this crate does not know (MG-REQ-0120).
    #[must_use]
    pub fn text<T, V>(&self) -> T
    where
        T: From<(&'static str, Vec<(&'static str, V)>)>,
        V: From<String> + From<T>,
    {
        let variables = self.0.variables.iter().map(|(name, value)| {
            let value = match value {
                Said::Verbatim(text) => V::from(text.clone()),
                Said::Message(message) => V::from(message.text::<T, V>()),
            };
            (*name, value)
        });
        T::from((self.0.key, variables.collect()))
    }

    /// The values shown as they are.
    pub(crate) fn verbatim(&self) -> impl Iterator<Item = &str> {
        self.0
            .variables
            .iter()
            .filter_map(|(_, value)| match value {
                Said::Verbatim(text) => Some(text.as_str()),
                Said::Message(_) => None,
            })
    }
}

/// The [`Message`] of a key with its variables: `name = value`, or `name` alone for the
/// variable of that name.
///
/// # Examples
///
/// ```
/// use mergus_ports::message;
///
/// let path = "/data/orders.csv";
/// let empty = message!("ports-why-shorter", path);
/// assert_eq!(empty.to_string(), "ports-why-shorter path=`/data/orders.csv`");
/// ```
#[macro_export]
macro_rules! message {
    (@value $name:ident) => { $name };
    (@value $name:ident $value:expr) => { $value };
    ($key:expr $(, $name:ident $(= $value:expr)?)* $(,)?) => {
        $crate::Message::new($key)
            $(.with(stringify!($name), $crate::message!(@value $name $($value)?)))*
    };
}

impl From<String> for Said {
    fn from(value: String) -> Self {
        Self::Verbatim(value)
    }
}

/// What is shown as it displays itself.
macro_rules! verbatim {
    ($($(#[$when:meta])? $kind:ty),* $(,)?) => {
        $($(#[$when])? impl From<$kind> for Said {
            fn from(value: $kind) -> Self {
                Self::Verbatim(value.to_string())
            }
        })*
    };
}

verbatim!(
    &str,
    &String,
    &&String,
    u32,
    std::path::Display<'_>,
    io::Error,
    &io::Error,
    std::string::FromUtf8Error,
    serde_json::Error,
    arrow::error::ArrowError,
    #[cfg(feature = "real")]
    duckdb::Error,
    #[cfg(feature = "real")]
    &duckdb::Error,
    #[cfg(feature = "real")]
    getrandom::Error,
);

impl From<Message> for Said {
    fn from(value: Message) -> Self {
        Self::Message(value)
    }
}

impl From<&Said> for Said {
    fn from(value: &Said) -> Self {
        value.clone()
    }
}

impl From<io::Error> for Message {
    fn from(error: io::Error) -> Self {
        Self::said(error)
    }
}

/// The key and its variables, for a programmer; a person reads [`Message::text`].
impl fmt::Display for Message {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0.key)?;
        for (name, value) in &self.0.variables {
            write!(formatter, " {name}=`{value}`")?;
        }
        Ok(())
    }
}

impl fmt::Display for Said {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Verbatim(text) => formatter.write_str(text),
            Self::Message(message) => message.fmt(formatter),
        }
    }
}

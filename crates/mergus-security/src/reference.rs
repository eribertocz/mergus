//! Secret references: `{ secret = "<name>" }` and `{ file = "<path>" }` (MG-REQ-1001,
//! MG-REQ-1008).

use std::fmt;

use mergus_project::SecretForm;

/// A secret reference of a configuration file: where its value is, never the value.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reference {
    /// A secret by its name, which the chain of MG-REQ-1001 resolves.
    Name(SecretRef),
    /// The path of the file whose content is the value (MG-REQ-1008.4), as written.
    File(String),
}

impl Reference {
    /// Returns the reference written `text`: an inline table, as a
    /// [`ConfigFile`](mergus_project::ConfigFile) holds it, or the deprecated string
    /// `secret:<name>`; `None` when it is neither.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Some(match SecretForm::of_text(text)? {
            SecretForm::Name(name) | SecretForm::Deprecated(name) => Self::Name(SecretRef { name }),
            SecretForm::File(path) => Self::File(path),
        })
    }
}

/// Shows the reference as the inline table a person writes (MG-REQ-1008.3).
impl fmt::Display for Reference {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(name) => name.fmt(formatter),
            Self::File(path) => formatter.write_str(&SecretForm::File(path.clone()).text()),
        }
    }
}

/// A reference `{ secret = "<name>" }`, where `<name>` is a valid name (MG-REQ-0305). It
/// holds the name of a secret, never its value.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SecretRef {
    name: String,
}

impl SecretRef {
    /// Returns the reference written `text`, as [`Reference::parse`] does, or `None` when
    /// `text` names no secret.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match Reference::parse(text)? {
            Reference::Name(reference) => Some(reference),
            Reference::File(_) => None,
        }
    }

    /// Returns the reference to the secret `name`, or `None` when `name` is not a valid name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        mergus_project::is_valid_name(name).then(|| Self {
            name: name.to_owned(),
        })
    }

    /// Returns the reference to `name`, a constant the crate knows is a valid name.
    pub(crate) fn known(name: &'static str) -> Self {
        Self {
            name: name.to_owned(),
        }
    }

    /// Returns the name of the secret.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the environment variable that answers first: `MERGUS_SECRET_<NAME>`, `<NAME>`
    /// being the name in ASCII upper case (MG-REQ-1001.1).
    #[must_use]
    pub fn variable(&self) -> String {
        format!("MERGUS_SECRET_{}", self.name.to_ascii_uppercase())
    }
}

/// Shows the reference as a person writes it: `{ secret = "<name>" }` (MG-REQ-1008.3).
impl fmt::Display for SecretRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&SecretForm::Name(self.name.clone()).text())
    }
}

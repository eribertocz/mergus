//! The errors of the adapter contract.

use std::error::Error;
use std::fmt;

use arrow::error::ArrowError;
use mergus_contracts::{Text, Told, Value, displayed, text};

use crate::{Requirement, VersionRef};

/// Why an adapter operation failed. Later versions may add variants.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AdapterError {
    /// The Arrow stream failed.
    Arrow(#[from] ArrowError),
    /// The storage failed.
    Storage(#[source] Box<dyn Error + Send + Sync>),
    /// The table cannot be read at the version: the version has expired or does not exist
    /// (MG-REQ-0252).
    VersionUnavailable {
        /// The table that was read.
        table: String,
        /// The version it was read at.
        version: VersionRef,
    },
}

impl Told for AdapterError {
    fn text(&self) -> Text {
        match self {
            Self::Arrow(error) => text!("adapter-arrow", error = error.to_string()),
            Self::Storage(cause) => {
                let told = cause.downcast_ref::<Telling>().map(|told| &told.text);
                let told = told.or_else(|| cause.downcast_ref()).cloned();
                let cause = told.unwrap_or_else(|| Text::verbatim(cause.to_string()));
                text!("adapter-storage", cause)
            }
            Self::VersionUnavailable { table, version } => text!(
                "adapter-version-unavailable",
                table,
                version = version.as_str()
            ),
        }
    }
}

displayed!(AdapterError);

/// A run needs write modes or features its adapter does not declare (MG-REQ-0287).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct CapabilityError {
    /// The requirements not declared, in the order they were needed.
    pub missing: Vec<Requirement>,
}

impl Told for CapabilityError {
    fn text(&self) -> Text {
        let missing = self.missing.iter().map(Told::text).collect();
        text!(
            "adapter-not-declared",
            missing = Value::Listed(missing, ", ")
        )
    }
}

displayed!(CapabilityError);

/// The cause of [`AdapterError::Storage`] with what it tells a person.
#[derive(Debug)]
struct Telling {
    text: Text,
    cause: Box<dyn Error + Send + Sync>,
}

impl fmt::Display for Telling {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.text.fmt(formatter)
    }
}

impl Error for Telling {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(self.cause.as_ref())
    }
}

impl AdapterError {
    /// The storage failed because of `cause`, which `text` tells to a person. A [`Text`]
    /// alone can be the cause too; any other is shown as it displays itself.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_adapter::AdapterError;
    /// use mergus_contracts::Text;
    ///
    /// let full = std::io::Error::other("os error 28");
    /// let failed = AdapterError::storage(Text::verbatim("the disk is full"), full);
    /// assert_eq!(failed.to_string(), "storage failed: the disk is full");
    /// assert!(failed.cause::<std::io::Error>().is_some());
    /// ```
    #[must_use]
    pub fn storage(text: Text, cause: impl Error + Send + Sync + 'static) -> Self {
        let cause = Box::new(cause);
        Self::Storage(Box::new(Telling { text, cause }))
    }

    /// The first cause of the failure of the storage that is an `E`.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_adapter::AdapterError;
    /// use mergus_contracts::Text;
    ///
    /// let full = std::io::Error::other("os error 28");
    /// let failed = AdapterError::storage(Text::verbatim("the disk is full"), full);
    /// assert!(failed.cause::<std::io::Error>().is_some());
    /// assert!(failed.cause::<std::fmt::Error>().is_none());
    /// ```
    #[must_use]
    pub fn cause<E: Error + 'static>(&self) -> Option<&E> {
        let mut cause: Option<&(dyn Error + 'static)> = match self {
            Self::Storage(source) => Some(source.as_ref()),
            _ => None,
        };
        while let Some(error) = cause {
            if let Some(found) = error.downcast_ref() {
                return Some(found);
            }
            cause = error.source();
        }
        None
    }
}

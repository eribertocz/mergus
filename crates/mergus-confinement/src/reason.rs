//! Why a child was not started, as a message of `locales/` (MG-REQ-1318).

use std::{fmt, io};

/// The key of a message and its variables. This crate knows no text of a person: a crate above
/// turns it into one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reason {
    /// The key.
    pub key: &'static str,
    /// The variables, by their names.
    pub variables: Vec<(&'static str, String)>,
}

impl Reason {
    /// The message `key` about `subject`.
    pub(crate) fn new(key: &'static str, subject: impl fmt::Display) -> Self {
        Self {
            key,
            variables: vec![("subject", subject.to_string())],
        }
    }

    /// The reason in `error`, or what the system says in it.
    #[must_use]
    pub fn of(error: &io::Error) -> Self {
        let own = error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<Self>());
        own.cloned()
            .unwrap_or_else(|| Self::new("confinement-said", error))
    }
}

/// The key and its variables, for a programmer.
impl fmt::Display for Reason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.key)?;
        for (name, value) in &self.variables {
            write!(formatter, " {name}=`{value}`")?;
        }
        Ok(())
    }
}

impl std::error::Error for Reason {}

impl From<Reason> for io::Error {
    fn from(reason: Reason) -> Self {
        Self::other(reason)
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::Reason;

    #[test]
    fn mg_req_1318_2_a_reason_is_a_key_and_its_variables() {
        let own = Reason::new("confinement-no-rules", "Landlock");
        assert_eq!(Reason::of(&own.clone().into()), own);
        assert_eq!(own.to_string(), "confinement-no-rules subject=`Landlock`");
        let said = Reason::of(&io::Error::other("the disk is gone"));
        assert_eq!(said, Reason::new("confinement-said", "the disk is gone"));
    }
}

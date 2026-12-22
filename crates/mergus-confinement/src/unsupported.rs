//! A system Mergus is not released for: nothing is started.

use crate::{Command, ConfinedChild, ConfinementError};

/// Always fails: no mechanism is known.
pub(crate) fn check() -> Result<(), ConfinementError> {
    Err(ConfinementError::Missing {
        mechanism: "a mechanism for this operating system",
        detail: std::env::consts::OS.to_owned(),
    })
}

/// Never starts anything.
pub(crate) fn spawn(_command: &Command) -> Result<ConfinedChild, ConfinementError> {
    check()?;
    Err(ConfinementError::Missing {
        mechanism: "a mechanism for this operating system",
        detail: std::env::consts::OS.to_owned(),
    })
}

//! A system Mergus is not released for: nothing is started.

use crate::{Command, ConfinedChild, ConfinementError, Reason};

/// Always fails: no mechanism is known.
pub(crate) fn check() -> Result<(), ConfinementError> {
    Err(ConfinementError::Missing {
        mechanism: "none",
        detail: Reason::new("confinement-said", std::env::consts::OS),
    })
}

/// Never starts anything.
pub(crate) fn spawn(_command: &Command) -> Result<ConfinedChild, ConfinementError> {
    check()?;
    Err(ConfinementError::Missing {
        mechanism: "none",
        detail: Reason::new("confinement-said", std::env::consts::OS),
    })
}

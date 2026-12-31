//! Why a command ends before its work is done, in one place for every command.

use mergus_contracts::Diagnostic;
use mergus_cycle::{CycleError, Stop};

use super::cycle::Ending;
use super::error::CommandError;
use super::exit;

/// Why a command ends early.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Halt {
    /// Its cancel token was set (MG-REQ-0710.2).
    Cancelled,
    /// The project, or what is asked of it, has these problems.
    Refused(Vec<Diagnostic>),
    /// What is asked of a project whose models have no error cannot be done, so that nothing is
    /// executed, not even its loads (MG-REQ-0719.4).
    Impossible(Vec<Diagnostic>),
    /// It cannot work.
    Failed(CommandError),
}

impl Halt {
    /// The same halt, of a project whose models have no error.
    pub(crate) fn whatever_the_models(self) -> Self {
        match self {
            Self::Refused(diagnostics) => Self::Impossible(diagnostics),
            halt => halt,
        }
    }

    /// How the command ends: a cancelled one with exit code 7, a refused one with that of its
    /// diagnostics.
    ///
    /// # Errors
    ///
    /// Fails with the error of a command that cannot work.
    pub(crate) fn ending(self) -> Result<Ending, CommandError> {
        match self {
            Self::Cancelled => Ok((exit::CANCELLED, Vec::new())),
            Self::Refused(diagnostics) | Self::Impossible(diagnostics) => {
                Ok((exit::SUCCESS, diagnostics))
            }
            Self::Failed(error) => Err(error),
        }
    }
}

impl From<Stop> for Halt {
    fn from(stop: Stop) -> Self {
        match stop {
            Stop::Cancelled => Self::Cancelled,
            Stop::Refused(diagnostics) => Self::Refused(diagnostics),
            Stop::Failed(error) => Self::Failed(error.into()),
        }
    }
}

impl From<CommandError> for Halt {
    fn from(error: CommandError) -> Self {
        Self::Failed(error)
    }
}

impl From<CycleError> for Halt {
    fn from(error: CycleError) -> Self {
        Self::Failed(error.into())
    }
}

impl From<Diagnostic> for Halt {
    fn from(diagnostic: Diagnostic) -> Self {
        Self::Refused(vec![diagnostic])
    }
}

impl From<Vec<Diagnostic>> for Halt {
    fn from(diagnostics: Vec<Diagnostic>) -> Self {
        Self::Refused(diagnostics)
    }
}

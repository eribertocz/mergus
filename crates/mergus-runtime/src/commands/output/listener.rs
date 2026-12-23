//! Who hears a command: the edge that asked for it.

use std::time::Duration;

use mergus_contracts::ValidDocument;

use crate::commands::diagnostic::Resolved;
use crate::commands::error::CliError;
use crate::commands::outcome::Outcome;

/// One thing a command says, in the order it says them.
#[derive(Debug)]
#[non_exhaustive]
pub enum Message<'m> {
    /// An event of `contracts/events.md`, already in the journal of a command that has one.
    Event(&'m ValidDocument),
    /// An error or a warning, for a person: it has its event too, unless it comes beside a
    /// document or after the last event, when a [`Message::Log`] says it to a program.
    Diagnostic(&'m Resolved<'m>),
    /// An error that is not in the catalog, one line of text.
    Unexpected(&'m str),
    /// One line of the log of the command (MG-REQ-1128), without its line ending.
    Log(&'m str),
    /// What the command made.
    Outcome(&'m Outcome),
    /// The result of the command, as text for a person.
    Text(&'m str),
    /// One line for a person, after the diagnostics.
    Note(&'m str),
    /// What the person who answers reads.
    Question(&'m str),
    /// One line of the event stream of a run `schedule` started, as it is (MG-REQ-0748.5).
    Relayed(&'m str),
    /// A decision of the scheduler (MG-REQ-0748.5).
    Decision(&'m str),
    /// The relayed events are all the command has to show: its own stay in its journal.
    OnlyRelayed,
    /// A stage of the run ended.
    Stage {
        /// Its number.
        number: u8,
        /// How long it took.
        duration: Duration,
    },
}

/// Hears a command while it runs.
pub trait Listener {
    /// Hears `message`.
    ///
    /// # Errors
    ///
    /// Fails when it cannot pass the message on, which ends the command with an internal
    /// error.
    fn hear(&mut self, message: Message<'_>) -> Result<(), CliError>;

    /// What this edge showed, for the record of an idempotency key (MG-REQ-1313).
    fn transcript(&mut self) -> Transcript;

    /// Shows `transcript` again, in place of the command (MG-REQ-1313).
    ///
    /// # Errors
    ///
    /// Fails when it cannot be shown.
    fn replay(&mut self, transcript: &Transcript) -> Result<(), CliError>;
}

/// What an edge showed of a command, in its own form: the record of an idempotency key keeps
/// it, and only the edge reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Transcript {
    /// Its standard output, or what the edge answers with.
    pub stdout: String,
    /// Its standard error, empty for an edge that has none.
    pub stderr: String,
}

impl<L: Listener + ?Sized> Listener for &mut L {
    fn hear(&mut self, message: Message<'_>) -> Result<(), CliError> {
        (**self).hear(message)
    }

    fn transcript(&mut self) -> Transcript {
        (**self).transcript()
    }

    fn replay(&mut self, transcript: &Transcript) -> Result<(), CliError> {
        (**self).replay(transcript)
    }
}

//! Who hears a command: the edge that asked for it.

use std::time::Duration;

use mergus_contracts::{Text, ValidDocument};

use super::{CommandError, Outcome, Resolved};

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
    Unexpected(&'m Text),
    /// One line of the log of the command (MG-REQ-1128), without its line ending.
    Log(&'m str),
    /// What the command made.
    Outcome(&'m Outcome),
    /// One line for a person, after the diagnostics.
    Note(&'m Text),
    /// What the person who answers reads.
    Question(&'m Text),
    /// One line of the event stream of a run `schedule` started, as it is (MG-REQ-0748.5).
    Relayed(&'m str),
    /// One line of what happened while the command goes on: what a run found, or a decision of
    /// the scheduler (MG-REQ-0748.5).
    Progress(&'m Text),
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

/// Hears a command while it runs: the edge that asked for it.
///
/// A listener that cannot pass a message on stops the command with an internal error,
/// `MG-1304`, but never leaves it half done. No step starts after it, the journal gets every
/// event until `run_finished` whether it is heard or not, the audit log gets its entry, and the
/// locks, the lease and the scratch directory are freed. Computed steps stay as candidates for
/// the next run. What was published before stays published, as its `published` event and the
/// journal say. An edge that must not stop a command when its caller leaves, such as one over
/// HTTP, keeps listening and returns `Ok`.
///
/// # Examples
///
/// ```
/// use mergus_runtime::{CommandError, Listener, Message, Transcript};
///
/// /// Keeps each event as a line of JSON.
/// #[derive(Default)]
/// struct Lines(String);
///
/// impl Listener for Lines {
///     fn hear(&mut self, message: Message<'_>) -> Result<(), CommandError> {
///         if let Message::Event(event) = message {
///             self.0.push_str(&format!("{}\n", event.value()));
///         }
///         Ok(())
///     }
///
///     fn transcript(&mut self) -> Transcript {
///         Transcript { stdout: self.0.clone(), stderr: String::new() }
///     }
///
///     fn replay(&mut self, transcript: &Transcript) -> Result<(), CommandError> {
///         self.0.clone_from(&transcript.stdout);
///         Ok(())
///     }
/// }
///
/// let mut first = Lines("{}\n".to_owned());
/// let mut second = Lines::default();
/// second.replay(&first.transcript()).unwrap();
/// assert_eq!(second.0, "{}\n");
/// ```
pub trait Listener {
    /// Hears `message`.
    ///
    /// # Errors
    ///
    /// Fails when it cannot pass the message on, which ends the command with an internal
    /// error, in good order.
    fn hear(&mut self, message: Message<'_>) -> Result<(), CommandError>;

    /// What this edge showed, for the record of an idempotency key (MG-REQ-1313).
    fn transcript(&mut self) -> Transcript;

    /// Shows `transcript` again, in place of the command (MG-REQ-1313).
    ///
    /// # Errors
    ///
    /// Fails when it cannot be shown.
    fn replay(&mut self, transcript: &Transcript) -> Result<(), CommandError>;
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
    fn hear(&mut self, message: Message<'_>) -> Result<(), CommandError> {
        (**self).hear(message)
    }

    fn transcript(&mut self) -> Transcript {
        (**self).transcript()
    }

    fn replay(&mut self, transcript: &Transcript) -> Result<(), CommandError> {
        (**self).replay(transcript)
    }
}

//! The output of a command that writes a journal and, with `--json`, prints one document
//! (MG-REQ-0261.1): its events are journaled as they come but held back from standard output;
//! when it succeeds it prints its document alone, otherwise the events it held.

use mergus_contracts::ValidDocument;

use super::{Output, write};
use crate::error::CliError;
use crate::exit;

/// What the output held back.
#[derive(Default)]
pub(super) struct Held {
    /// Every event line, in order.
    pub(super) events: Vec<String>,
    /// The document printed when the command succeeds.
    document: Option<String>,
    /// Whether nothing held is printed, whatever the exit code (MG-REQ-0748.5).
    silent: bool,
}

impl Output<'_> {
    /// With `--json`, holds every later event back from standard output until
    /// [`Output::release`].
    pub(super) fn hold_events(&mut self) {
        if self.json {
            self.held = Some(Held::default());
        }
    }

    /// Keeps `document` to print, alone, when the command ends with success.
    pub(crate) fn hold_document(&mut self, document: &ValidDocument) {
        if let Some(held) = self.held.as_mut() {
            held.document = Some(format!("{}\n", document.value()));
        }
    }

    /// Prints what was held: the document alone when the command ended with `code` 0 and
    /// has one, otherwise every event held.
    pub(super) fn release(&mut self, code: u8) -> Result<(), CliError> {
        let Some(held) = self.held.take().filter(|held| !held.silent) else {
            return Ok(());
        };
        match held.document {
            Some(document) if code == exit::SUCCESS => write(self.stdout, &document),
            _ => held
                .events
                .iter()
                .try_for_each(|line| write(self.stdout, line)),
        }
    }
}

impl Output<'_> {
    /// Writes `line`, one line of the event stream of a run `schedule` started, to standard
    /// output as it is (MG-REQ-0748.5).
    pub(crate) fn passthrough(&mut self, line: &str) -> Result<(), CliError> {
        write(self.stdout, &format!("{line}\n"))
    }

    /// Drops the events held back, so that `schedule --json` prints none of its own once its
    /// loop ran (MG-REQ-0748.5).
    pub(crate) fn discard_held(&mut self) {
        if self.held.is_some() {
            self.held = Some(Held {
                silent: true,
                ..Held::default()
            });
        }
    }
}

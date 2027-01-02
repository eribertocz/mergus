//! The failure of one step of a run.

use mergus_contracts::{Text, Told, displayed, text};

/// A failure of one extraction or one step, with the code of the crate that found it.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct StepFailure {
    /// The table extracted or the model computed.
    pub name: String,
    /// Its `MG-####` code (MG-REQ-0008); `None` for a port failure without one.
    pub code: Option<&'static str>,
    /// The rule of Pauta that it breaks, such as `T203` (MG-REQ-0600.4).
    pub rule: Option<String>,
    /// What failed.
    pub message: Text,
}

impl Told for StepFailure {
    fn text(&self) -> Text {
        text!(
            "plan-step-failure",
            name = &self.name,
            message = &self.message
        )
    }
}

displayed!(StepFailure);

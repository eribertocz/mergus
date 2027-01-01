//! What a command made, as data: the `result` of its `run_finished` (MG-REQ-0265).

use mergus_contracts::generated::mergus_events_v1::CommandResult;

use super::Output;

/// A result without any member, for a command to set its own.
pub(crate) fn no_result() -> CommandResult {
    CommandResult {
        declared: None,
        models: None,
        catalog: None,
        model: None,
        secrets: None,
        plan: None,
        python: None,
        preview: None,
        examples: None,
        parameters: None,
        store_open: None,
        catalog_move: None,
        table_renamed: None,
        loaded: None,
        versions: None,
    }
}

impl Output<'_> {
    /// Keeps `result` for `run_finished`, whatever the exit code (MG-REQ-0265.1). Only
    /// commands that write no journal have one (MG-REQ-0265.6).
    pub(crate) fn set_result(&mut self, result: CommandResult) {
        self.result = Some(result);
    }
}

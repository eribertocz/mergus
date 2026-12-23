//! The log lines of a command, which standard error repeats with `--json` (MG-REQ-1128.1).

use super::Ops;

impl Ops<'_> {
    /// The lines written to the log file since the last call.
    pub(crate) fn take_log_lines(&mut self) -> Vec<String> {
        self.log.take_written()
    }
}

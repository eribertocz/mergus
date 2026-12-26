//! The trace a command belongs to: that of its caller, given in the variable `TRACEPARENT`
//! (MG-REQ-1458.1). It names the events and the log lines of the command, and decides nothing.

use mergus_contracts::TraceId;
use mergus_ports::Environment;

/// The variable that hands a trace to a program.
pub(crate) const TRACEPARENT: &str = "TRACEPARENT";

/// The trace the caller of the process gave; `None` without one, or with a malformed one
/// (MG-REQ-1458.2).
pub(crate) fn of(environment: &dyn Environment) -> Option<TraceId> {
    TraceId::parse(&environment.var(TRACEPARENT)?)
}

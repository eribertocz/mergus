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

#[cfg(test)]
mod tests {
    use mergus_sim::SimEnvironment;

    use super::{TRACEPARENT, of};

    #[test]
    fn mg_req_1458_1_the_trace_of_the_caller_is_that_of_the_command() {
        let trace = "0af7651916cd43dd8448eb211c80319c";
        let header = format!("00-{trace}-b7ad6b7169203331-01");
        for (variables, given) in [
            (vec![(TRACEPARENT, header.as_str())], Some(trace)),
            (vec![(TRACEPARENT, trace)], None),
            (vec![], None),
        ] {
            let found = of(&SimEnvironment::new(variables, None));
            assert_eq!(found.as_ref().map(|found| found.as_str()), given);
        }
    }
}

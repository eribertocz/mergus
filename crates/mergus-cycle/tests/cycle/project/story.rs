//! What happens on a machine, written down.

use std::fmt::{Debug, Write as _};

use mergus_contracts::Diagnostic;
use mergus_contracts::generated::mergus_plan_v1::Step;
use mergus_cycle::{Accepted, CycleError, Rows, RunProgress, StepEnd, StepEvents, Stop};
use mergus_plan::{GateReport, Plan};
use mergus_ports::CancelToken;
use mergus_project::ReadProject;
use mergus_publish::ResultRecord;

/// What a run says, and the token that is cancelled when its steps start.
pub(super) struct Told(pub(super) String, pub(super) Option<CancelToken>);

impl StepEvents for Told {
    fn started(&mut self, step: &Step) {
        writeln!(self.0, "started {}", step.model).unwrap();
    }

    fn finished(&mut self, step: &Step, end: &StepEnd) {
        writeln!(self.0, "finished {} {}", step.model, end.succeeded).unwrap();
    }

    fn tested(&mut self, record: &ResultRecord) {
        writeln!(self.0, "tested {record:?}").unwrap();
    }
}

impl RunProgress for Told {
    fn planned(&mut self, plan: &Plan, _: &ReadProject) {
        write!(self.0, "planned\n{}", steps(plan)).unwrap();
    }

    fn accepted(&mut self, accepted: &Accepted) {
        writeln!(self.0, "accepted {accepted:?}").unwrap();
    }

    fn gated(&mut self, gates: &GateReport) {
        writeln!(self.0, "gated {}", gates.results().len()).unwrap();
    }

    fn executing(&mut self, plan: &Plan) -> Result<(), CycleError> {
        writeln!(self.0, "executing {}", plan.document().steps.len()).unwrap();
        self.1.iter().for_each(CancelToken::cancel);
        Ok(())
    }

    fn executed(&mut self) -> Result<(), CycleError> {
        self.0.push_str("executed\n");
        Ok(())
    }

    fn loaded(&mut self, loads: &Rows) -> Result<(), CycleError> {
        writeln!(self.0, "loaded {loads:?}").unwrap();
        Ok(())
    }

    fn read(&mut self, lineage: &Rows) -> Result<(), CycleError> {
        for row in lineage {
            writeln!(self.0, "read {row:?}").unwrap();
        }
        Ok(())
    }

    fn note(&mut self, line: &mergus_contracts::Text) -> Result<(), CycleError> {
        writeln!(self.0, "note {line}").unwrap();
        Ok(())
    }
}

/// `given`, written.
pub(super) fn shown<T: Debug>(given: Result<T, Stop>) -> Result<String, Stop> {
    given.map(|given| format!("{given:#?}"))
}

/// Each of `found`, on a line.
pub(super) fn lines(found: &[Diagnostic]) -> String {
    found.iter().map(|it| format!("{it:?}\n")).collect()
}

/// The steps of `plan`, each on a line.
pub(super) fn steps(plan: &Plan) -> String {
    let steps = plan.document().steps.iter();
    steps.map(|it| format!("  {it:?}\n")).collect()
}

/// `text` with each hash, 64 hexadecimal digits, named by its order.
pub(super) fn named_hashes(text: &str) -> String {
    let mut names: Vec<&str> = Vec::new();
    let mut named = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(|it: char| it.is_ascii_hexdigit()) {
        let digits = &rest[start..];
        let end = digits
            .find(|it: char| !it.is_ascii_hexdigit())
            .unwrap_or(digits.len());
        named.push_str(&rest[..start]);
        let hash = &digits[..end];
        if end == 64 {
            let at = names.iter().position(|name| *name == hash);
            let at = at.unwrap_or_else(|| {
                names.push(hash);
                names.len() - 1
            });
            write!(named, "<hash {at}>").unwrap();
        } else {
            named.push_str(hash);
        }
        rest = &digits[end..];
    }
    named + rest
}

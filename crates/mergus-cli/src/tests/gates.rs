//! MG-REQ-0720: the gates stage 4 of `mergus run` evaluates.

use std::path::Path;

use mergus_plan::{Gate, GateResult};
use mergus_runtime::{ReadPorts, read_project};

use super::run::orders;
use super::{ROOT, SQL_PARSER};
use crate::execution::gates::stage4;
use crate::pii;

/// MG-REQ-0720.1: from phase 0.6, stage 4 of a valid project checks the SQL safety gate;
/// the output contract and the storage rules wait for phases 0.8 and 0.11.
#[test]
fn mg_req_0720_sql_safety_checked_from_phase_0_6() {
    let files = orders();
    let ports = ReadPorts {
        files: &files,
        parser: &*SQL_PARSER,
        python: None,
        database: None,
    };
    let read = read_project(&ports, Path::new(ROOT)).unwrap();
    let pii = pii::of_read(&*SQL_PARSER, &read).unwrap().unwrap();
    let report = stage4(&read, &pii).unwrap();
    let result = |gate: Gate| {
        report
            .results()
            .iter()
            .find(|(found, _)| *found == gate)
            .map(|(_, result)| result.clone())
            .unwrap()
    };
    let later = |phase: &str| GateResult::NotApplicable {
        phase: phase.to_owned(),
    };
    assert_eq!(result(Gate::SqlSafety), GateResult::Passed);
    assert_eq!(result(Gate::OutputContract), later("0.8"));
    assert_eq!(result(Gate::StorageRules), later("0.11"));
    assert!(report.clear().is_ok(), "{report}");
}

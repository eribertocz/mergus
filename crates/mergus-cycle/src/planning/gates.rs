//! The gates stage 4 checks, for every command that plans (MG-REQ-0720), and the `pii` options
//! they need (MG-REQ-1035.5).

use std::collections::BTreeMap;

use mergus_contracts::{Diagnostic, Told};
use mergus_plan::{Gate, GateCheck, GateError, GateInput, GateReport, evaluate};
use mergus_ports::SqlParser;
use mergus_project::ReadProject;
use mergus_publish::ProjectPii;

use crate::{CycleError, Stop};

/// What the gates find in `read`: those this phase checks, the schema gate in stage 6, the others
/// waiting. The PII gate checks its gold columns (MG-REQ-1036.1). A query that changes something
/// or reads what it does not declare was already refused at validation (MG-REQ-0606), so the SQL
/// safety gate finds nothing here.
///
/// # Errors
///
/// Stops with the errors of its `pii` options, and when the parser cannot be reached.
pub(crate) fn gates(parser: &dyn SqlParser, read: &ReadProject) -> Result<GateReport, Stop> {
    let pii = project_pii(parser, read)?;
    // A gate this phase does not check yet waits for the phase of MG-REQ-0720.1.
    let later = |phase: &str| GateCheck::NotApplicable {
        phase: phase.to_owned(),
    };
    let checks = Gate::ALL
        .into_iter()
        .filter(|gate| *gate != Gate::Credentials)
        .map(|gate| {
            let check = match gate {
                Gate::Pii => GateCheck::Checked(pii.gold_gate()),
                // What they looked for is an error of the project in stage 1.
                Gate::TypePassport | Gate::Determinism | Gate::SqlSafety => {
                    GateCheck::Checked(Vec::new())
                }
                Gate::OutputContract => later("0.8"),
                Gate::StorageRules => later("0.12"),
                _ => GateCheck::InStage6,
            };
            (gate, check)
        })
        .collect();
    let input = GateInput {
        checks,
        ..GateInput::default()
    };
    evaluate(&input).map_err(|error| CycleError::Internal(error.text()).into())
}

/// The labels of the models of `read` and of the raw tables of its sources.
///
/// # Errors
///
/// Stops with one diagnostic per `MG-1011` and `MG-1012` error of their `pii` options
/// (MG-REQ-1035.5, MG-REQ-1035.7), and when the parser cannot be reached.
fn project_pii(parser: &dyn SqlParser, read: &ReadProject) -> Result<ProjectPii, Stop> {
    let pii = ProjectPii::of_read(read, parser, &BTreeMap::new())
        .map_err(|error| CycleError::Internal(error.text()))?;
    let errors = match pii {
        Ok(pii) => {
            let unknown = pii.unknown_columns();
            if unknown.is_empty() {
                return Ok(pii);
            }
            unknown
        }
        Err(errors) => errors,
    };
    let coded = errors.iter();
    let coded = coded.map(|error| Diagnostic::of_code(error.code(), error.text()));
    Err(coded.collect::<Vec<_>>().into())
}

/// One diagnostic per blocking error of `errors`.
pub(crate) fn blocked(errors: &[GateError]) -> Vec<Diagnostic> {
    let coded = errors.iter();
    coded
        .map(|error| Diagnostic::of_code(error.code, error.text()))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use mergus_plan::GateResult;
    use mergus_ports::FileSystem;
    use mergus_ports::real::RealSqlParser;
    use mergus_sim::SimFileSystem;

    use super::*;
    use crate::{ReadPorts, read_project};

    // size: one project and each gate of its plan
    /// MG-REQ-0720.1: from phase 0.6, stage 4 of a valid project checks the SQL safety gate;
    /// the output contract and the storage rules wait for phases 0.8 and 0.12.
    #[test]
    fn mg_req_0720_sql_safety_checked_from_phase_0_6() {
        let files = SimFileSystem::new();
        files
            .create_dir_all(Path::new("/project/code/models"))
            .unwrap();
        for (path, contents) in [
            ("code/project.toml", "name = \"sales\"\n"),
            (
                "code/models/stg_orders.model.yaml",
                "pauta: 1\nname: intermediate.stg_orders\ncode: {duckdb: stg_orders.sql}\n\
                 columns: {id: int32}\n",
            ),
            ("code/models/stg_orders.sql", "SELECT 1 AS id"),
            (
                "code/models/orders_big.model.yaml",
                "pauta: 1\nname: intermediate.orders_big\n\
                 inputs: {stg_orders: intermediate.stg_orders}\ncode: {duckdb: orders_big.sql}\n\
                 columns: {id: int32}\n",
            ),
            (
                "code/models/orders_big.sql",
                "SELECT id FROM stg_orders WHERE id > 1",
            ),
        ] {
            let path = Path::new("/project").join(path);
            files.write(&path, contents.as_bytes()).unwrap();
        }
        let parser = RealSqlParser::new();
        let ports = ReadPorts {
            files: &files,
            parser: &parser,
            python: None,
            database: None,
        };
        let read = read_project(&ports, Path::new("/project")).unwrap();
        let report = gates(&parser, &read).unwrap();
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
        assert_eq!(result(Gate::StorageRules), later("0.12"));
        assert!(report.clear().is_ok(), "{report}");
    }
}

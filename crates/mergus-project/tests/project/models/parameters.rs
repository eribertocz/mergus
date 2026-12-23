//! MG-REQ-0603: run parameters are named, of fixed types, and bound, never substituted.

use mergus_ports::{Database, DatabaseLocation, SqlValue};
use mergus_project::{LayoutError, RunParameters, read_sql_step};
use mergus_sim::{DatabaseFaults, SimDatabase};

use super::{PATH, known, parser, sql};

/// The statement of the fixture `parameters`, as `mergus-ports` describes it in
/// `mg_req_0604_schema_without_data`.
pub(super) const PARAMETERS_SQL: &str = "SELECT *, $run_date AS run_date\nFROM raw.erp__orders\n\
     WHERE updated_at >= CAST($period_start AS TIMESTAMPTZ) AND updated_at < \
     CAST($period_end AS TIMESTAMPTZ)\n";

/// The statement of the fixture `period_output`, as `mergus-ports` describes it in
/// `mg_req_0604_period_parameters_are_timestamptz`.
pub(super) const PERIOD_OUTPUT_SQL: &str = "SELECT CAST($period_start AS TIMESTAMPTZ) AS period_start, \
     CAST($period_end AS TIMESTAMPTZ) AS period_end, $run_date AS run_date\n";

/// The `(code, line, column)` of each problem of the fixture `name`, read as a step.
fn problems(name: &str) -> Vec<(&'static str, Option<usize>, Option<usize>)> {
    match read_sql_step(PATH, sql(name).as_bytes(), &known(), &parser()) {
        Err(LayoutError::Invalid(problems)) => problems
            .iter()
            .map(|problem| (problem.code(), problem.line(), problem.column()))
            .collect(),
        other => vec![(
            "unexpected",
            None,
            other.ok().map(|step| step.parameters.len()),
        )],
    }
}

#[test]
fn mg_req_0603_parameters_bound_not_substituted() {
    let text = sql("parameters");
    let step = read_sql_step(PATH, text.as_bytes(), &known(), &parser()).unwrap();
    // The text is the file, unchanged; the parameters are named by the parser, in the order
    // DuckDB numbers them. The statement reads each instant with `CAST(… AS TIMESTAMPTZ)`, the
    // parameter still named and bound.
    assert_eq!(step.text, text);
    assert_eq!(step.sql.as_str(), PARAMETERS_SQL);
    assert_eq!(step.parameters, ["run_date", "period_start", "period_end"]);

    // Each run parameter has its fixed type: `$run_date` a DATE, the periods TIMESTAMPTZ.
    let run = RunParameters {
        run_date: 20_419,
        run_time: 1_764_244_800_000_000,
        period_start: 1_764_201_600_000_000,
        period_end: 1_764_288_000_000_000,
    };
    let bound = step.bind(&run);
    assert_eq!(
        bound,
        [
            SqlValue::Date(20_419),
            SqlValue::TimestampTz(1_764_201_600_000_000),
            SqlValue::TimestampTz(1_764_288_000_000_000),
        ]
    );

    // At execution the database receives the statement with `$run_date` and the values
    // apart.
    let database = SimDatabase::new(0, DatabaseFaults::default());
    database.record_query(PARAMETERS_SQL, bound.clone(), Vec::new());
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    connection.query_arrow(&step.sql, &bound).unwrap();
    let queried = database.queried();
    assert_eq!(queried, [(PARAMETERS_SQL.to_owned(), bound)]);
    for name in ["$run_date", "$period_start", "$period_end"] {
        assert!(queried[0].0.contains(name), "{}", queried[0].0);
    }
    assert!(!queried[0].0.contains("20419"), "{}", queried[0].0);
    assert!(!queried[0].0.contains("1764201600"), "{}", queried[0].0);
}

#[test]
fn mg_req_0603_only_the_run_parameters_by_name() {
    // A name that is no parameter of the run or of the project is MG-0654, at the parameter.
    assert_eq!(
        problems("unknown_parameter"),
        [("MG-0654", Some(3), Some(16))]
    );
    // A positional parameter, `?` or `$1`, is MG-0603, at the parameter.
    assert_eq!(problems("positional"), [("MG-0603", Some(3), Some(18))]);
    assert_eq!(problems("numbered"), [("MG-0603", Some(3), Some(18))]);
}

#[test]
fn mg_req_0603_parameter_errors_name_the_parameter() {
    let message = |name: &str| match read_sql_step(PATH, sql(name).as_bytes(), &known(), &parser())
    {
        Err(LayoutError::Invalid(problems)) => problems[0].to_string(),
        other => format!("{other:?}"),
    };
    let unknown = message("unknown_parameter");
    assert!(unknown.contains("`$min_amount`"), "{unknown}");
    assert!(unknown.contains("`$run_date`"), "{unknown}");
    assert!(message("positional").contains("`?`"));
    assert!(message("numbered").contains("`$1`"));
}

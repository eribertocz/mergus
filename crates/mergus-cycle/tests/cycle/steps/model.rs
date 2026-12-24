//! The parameters and the schema of the query of a step.

use std::collections::BTreeMap;
use std::path::Path;

use mergus_ports::ResultColumn;
use mergus_ports::real::{RealDatabase, RealSqlParser};
use mergus_project::{KnownTables, read_configuration, read_layout, read_sql_step, sql_schema};

use super::{PATH, ROOT, project};

/// A model whose first step is `text`.
fn step(text: &str) -> String {
    "WITH a AS (\n    text\n)\nSELECT * FROM a\n".replace("text", text)
}

#[test]
fn mg_req_0674_parameters_bound_and_schema_prepared() {
    // The parameters of every step are bound, and the schema is that of the prepared query.
    let text = step("SELECT $run_date AS day, amount FROM erp__sales WHERE sold_at < $period_end");
    let (files, root) = (project(&text), Path::new(ROOT));
    let layout = read_layout(&files, root).unwrap();
    let known = KnownTables::new(&layout, &read_configuration(&files, root).unwrap());
    let read = read_sql_step(PATH, text.as_bytes(), &known, &RealSqlParser::new()).unwrap();
    assert_eq!(read.parameters, ["run_date", "period_end"]);
    assert_eq!(read.text, text);
    assert_eq!(
        read.sql.as_str(),
        step(
            "SELECT $run_date AS day, amount FROM raw.erp__sales WHERE sold_at < \
             CAST($period_end AS TIMESTAMPTZ)"
        )
    );
    let database = RealDatabase::caching_in(Path::new("/nonexistent"));
    let column = |name: &str, data_type: &str| ResultColumn {
        name: name.to_owned(),
        data_type: data_type.to_owned(),
    };
    let sales = vec![column("amount", "BIGINT"), column("sold_at", "TIMESTAMP")];
    let inputs = BTreeMap::from([("raw.erp__sales".to_owned(), sales)]);
    assert_eq!(
        sql_schema(&database, &read, &inputs).unwrap(),
        [column("day", "DATE"), column("amount", "BIGINT")]
    );
}

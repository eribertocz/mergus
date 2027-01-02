//! MG-REQ-1036.2: the error of a column of a gold model that is not resolved, with DuckDB's real
//! parser.

use std::collections::BTreeMap;

use mergus_plan::GateError;
use mergus_ports::real::RealSqlParser;
use mergus_publish::{PiiModel, ProjectPii};
use serde_json::Value;

use super::{PY, options, source};

#[path = "../../../../mergus-plan/tests/plan/lineage/parts.rs"]
mod parts;

use parts::PARTS;

/// The error of the gate of stage 6 for the gold model `customers` at `path`, whose code is
/// `code` and whose one column is `doc`; it reads `stg`, whose code is `upstream`.
fn refused(path: &str, code: &str, upstream: &str) -> GateError {
    let inputs = ["raw.customers", "stg"].map(str::to_owned);
    let columns = BTreeMap::from([
        ("gold.crm.customers".to_owned(), vec!["doc".to_owned()]),
        ("stg".to_owned(), vec!["doc".to_owned()]),
    ]);
    let customers = options("gold.crm.customers", path, Value::Null);
    let stg = options("stg", "code/models/stg.sql", Value::Null);
    let models = [
        PiiModel {
            options: &stg,
            code: upstream,
            inputs: &inputs[..1],
            tables: BTreeMap::new(),
        },
        PiiModel {
            options: &customers,
            code,
            inputs: &inputs,
            tables: BTreeMap::new(),
        },
    ];
    let pii = ProjectPii::of(&models, &[source()], &RealSqlParser::new(), &columns).unwrap();
    let mut gate = pii.unwrap().stage6_errors(&columns).1;
    assert_eq!(gate.len(), 1, "{code}: {gate:?}");
    gate.remove(0)
}

/// The error of a column of a model that is not resolved says which part is not followed, then
/// the entry of a personal column, then the one of a column that is not.
#[test]
fn mg_req_1036_2_an_error_names_the_part_that_is_not_followed() {
    let sql = "code/models/gold/crm/customers.sql";
    let plain = "SELECT id FROM raw.customers";
    let check = |error: &GateError, part: &str| {
        assert_eq!(
            error.message,
            format!(
                "the gold column `doc` is labelled `pii` and is not allowed: Mergus does not \
                 follow {part}, so every column of the model takes the labels of all that it reads"
            )
        );
        assert_eq!(
            error.fix,
            "write `personal_data: true` in the column `doc` of the declaration; or, if the \
             column is not personal, write `personal_data: false` in the column `doc` of the \
             declaration, or name the column by its table in a query that Mergus follows"
        );
    };
    for (code, part) in PARTS {
        check(
            &refused(sql, code, plain),
            part.unwrap_or("a part of its query"),
        );
    }
    let python = refused("code/models/gold/crm/customers.py", PY, plain);
    check(&python, "the code of a Python model");
    let over = refused(
        sql,
        "SELECT * FROM stg",
        "SELECT #1 AS doc FROM raw.customers",
    );
    check(&over, "a `*` over `stg`, whose own code is not followed");
}

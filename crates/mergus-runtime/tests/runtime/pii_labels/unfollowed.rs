//! MG-REQ-1036.2: the error of a column of a gold model that is not resolved, with DuckDB's real
//! parser.

use std::collections::BTreeMap;

use mergus_plan::GateError;
use mergus_ports::real::RealSqlParser;
use mergus_project::Publication;
use mergus_runtime::{PiiModel, ProjectPii};
use serde_json::Value;

use super::{PY, options, source};

/// The part each query has that is not followed; one has none that the parse can tell.
const PARTS: &[(&str, &str)] = &[
    (
        "SELECT c AS doc FROM raw.erp__customers AS c",
        "a part of its query",
    ),
    (
        "SELECT (SELECT 1) AS doc FROM raw.erp__customers",
        "a subquery in the select list",
    ),
    (
        "SELECT 1 + abs((SELECT 1)) FROM raw.erp__customers",
        "a subquery in the select list",
    ),
    (
        "SELECT list_transform([1], lambda n: n) AS doc FROM raw.erp__customers",
        "a lambda function",
    ),
    (
        "SELECT #1 AS doc FROM raw.erp__customers",
        "a position such as `#1`",
    ),
    ("SELECT COLUMNS('id') FROM raw.erp__customers", "`COLUMNS`"),
    (
        "SELECT max(COLUMNS(*)) FROM raw.erp__customers",
        "`COLUMNS`",
    ),
    (
        "SELECT * REPLACE (1 AS id) FROM raw.erp__customers",
        "a `*` with `REPLACE`",
    ),
    (
        "SELECT id, upper(email) FROM raw.erp__customers",
        "a column without a name, which `AS` gives",
    ),
    (
        "SELECT a AS doc FROM raw.erp__customers AS c(a, b)",
        "a table alias that names its columns, such as `t(a, b)`",
    ),
    (
        "SELECT * FROM raw.erp__customers, unnest([1]) AS u(n)",
        "a table function in `FROM`",
    ),
    (
        "SELECT c.* FROM raw.erp__customers AS c JOIN (VALUES (1)) AS v ON true",
        "a `VALUES` list",
    ),
    (
        "SELECT id FROM raw.erp__customers UNION ALL SELECT #1 FROM raw.erp__customers",
        "a position such as `#1`",
    ),
    (
        "WITH q AS (SELECT * REPLACE (1 AS id) FROM raw.erp__customers) SELECT * FROM q",
        "a `*` with `REPLACE`",
    ),
    (
        "WITH RECURSIVE q AS (SELECT id FROM raw.erp__customers UNION ALL \
         SELECT id FROM q WHERE false) SELECT id FROM q",
        "a recursive common table expression",
    ),
    // A part that is followed is not named.
    (
        "SELECT c AS doc, id, * FROM (SELECT * FROM raw.erp__customers) AS c \
         WHERE id IN (SELECT 1)",
        "a part of its query",
    ),
];

/// The error of the gate of stage 6 for the gold model `customers` at `path`, whose code is
/// `code` and whose one column is `doc`; it reads `stg`, whose code is `upstream`.
fn refused(path: &str, code: &str, upstream: &str) -> GateError {
    let inputs = ["raw.erp__customers", "stg"].map(str::to_owned);
    let columns = BTreeMap::from([
        ("customers".to_owned(), vec!["doc".to_owned()]),
        ("stg".to_owned(), vec!["doc".to_owned()]),
    ]);
    let customers = options("customers", path, Value::Null);
    let mut stg = options("stg", "models/stg.sql", Value::Null);
    stg.publication = Publication::Intermediate;
    let models = [
        PiiModel {
            options: &stg,
            code: upstream,
            inputs: &inputs[..1],
        },
        PiiModel {
            options: &customers,
            code,
            inputs: &inputs,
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
    let sql = "models/gold/crm/customers.sql";
    let plain = "SELECT id FROM raw.erp__customers";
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
            "pii = { doc = { allow = true, reason = \"<why>\" } }; or, if the column is not \
             personal, pii = { doc = { none = true, reason = \"<why>\" } }, or name the column \
             by its table in a query that Mergus follows"
        );
    };
    for (code, part) in PARTS {
        check(&refused(sql, code, plain), part);
    }
    let python = refused("models/gold/crm/customers.py", PY, plain);
    check(&python, "the code of a Python model");
    let over = refused(
        sql,
        "SELECT * FROM stg",
        "SELECT #1 AS doc FROM raw.erp__customers",
    );
    check(&over, "a `*` over `stg`, whose own code is not followed");
}

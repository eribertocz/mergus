//! The code of the fingerprint of a `.sql` model.

use mergus_plan::sql_code;
use mergus_ports::SqlParser as _;
use mergus_ports::real::RealSqlParser;
use mergus_project::{canonical_sql, read_sql_steps};

#[test]
fn mg_req_0678_fingerprint_ignores_sql_layout() {
    let parser = RealSqlParser::new();
    let code = |text: &str| sql_code(&serde_json::from_str(&parser.parse(text).unwrap()).unwrap());
    let plain = code("WITH a AS (SELECT id FROM sales) SELECT * FROM a");
    for same in [
        "-- A title\nWITH a AS (\n    SELECT id -- a note\n    FROM sales\n)\n\
         /* Another */\nSELECT * FROM a\n",
        "with a as (select id from sales)\r\nselect * from a;\r\n",
    ] {
        assert_eq!(code(same), plain, "{same}");
    }
    // MG-REQ-0677.4: the one form of a file is the same query.
    let written = "WITH a /* raw */ (id) AS NOT MATERIALIZED (SELECT 'x\n  y' -- with )\n ), \"b\" AS \
                   (SELECT * FROM a) SELECT * FROM b;";
    let form = canonical_sql(&read_sql_steps(written).unwrap()).unwrap();
    assert_eq!(code(&form), code(written), "{form}");
    for other in [
        "WITH b AS (SELECT id FROM sales) SELECT * FROM b",
        "WITH a AS (SELECT id FROM stores) SELECT * FROM a",
    ] {
        assert_ne!(code(other), plain, "{other}");
    }
}

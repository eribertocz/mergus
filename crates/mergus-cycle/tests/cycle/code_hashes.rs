//! The hashes of the code of a model: MG-REQ-1204.1, MG-REQ-1204.2.

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};

use mergus_plan::{PlanModel, PlanRequest, plan, sql_code};
use mergus_ports::SqlParser as _;
use mergus_ports::real::RealSqlParser;
use mergus_sim::WrittenModel;

use crate::run_cycle::fixture::{project, read};

/// The code a `.sql` model holding `text` enters its hashes with.
fn sql(parser: &RealSqlParser, text: &str) -> String {
    sql_code(&serde_json::from_str(&parser.parse(text).unwrap()).unwrap())
}

/// The fingerprint and the definition hash of the one model `orders` whose code is `code`.
fn hashes(code: &str) -> (String, String) {
    let model = PlanModel {
        name: "orders".to_owned(),
        model_id: "m_orders".to_owned(),
        code: code.to_owned(),
        config: BTreeMap::new(),
        inputs: BTreeMap::new(),
        published: true,
        steps: Vec::new(),
    };
    let selected = BTreeSet::from(["orders".to_owned()]);
    let planned = plan(&[model], &PlanRequest::new("0.8.0", "prod", selected)).unwrap();
    let step = &planned.document().steps[0];
    (
        step.fingerprint.clone(),
        planned.definition("orders").unwrap().to_owned(),
    )
}

/// MG-REQ-1204.1: comments, whitespace, line ends and keyword case are form only; any other
/// change of the tree changes both hashes.
fn assert_form_only(parser: &RealSqlParser) {
    let base = sql(parser, "SELECT id, amount FROM orders\n");
    let form = sql(
        parser,
        "-- the orders\r\nselect id,\r\n       amount   /* paid */\r\n  from orders",
    );
    assert_eq!(base, form);
    assert_eq!(hashes(&base), hashes(&form));
    assert!(!base.contains("query_location"));
    // DuckDB keeps no order of the columns of an `EXCLUDE`.
    let one = sql(parser, "SELECT * EXCLUDE (id, note) FROM orders");
    let other = sql(parser, "SELECT * EXCLUDE (note, id) FROM orders");
    assert_eq!(one, other);
    assert_eq!(hashes(&one), hashes(&other));
    let changed = sql(parser, "SELECT id, amount FROM orders WHERE amount > 0\n");
    assert_ne!(hashes(&base).0, hashes(&changed).0);
    assert_ne!(hashes(&base).1, hashes(&changed).1);
}

/// MG-REQ-1204.2: a `.py` model's code is its text, CRLF turned into LF.
fn assert_python_text() {
    let python = |text: &str| {
        let orders = WrittenModel::python("gold.orders", &[], &["id: int32"], ("orders", text));
        let mut files = orders.files();
        files.push((
            "code/project.toml".to_owned(),
            "name = \"sales\"\n".to_owned(),
        ));
        let files: Vec<_> = files
            .iter()
            .map(|(at, it)| (at.as_str(), it.as_str()))
            .collect();
        read(&project(&files)).models[0].definition_code.clone()
    };
    assert_eq!(python("df = 1\r\n"), "df = 1\n");
    assert_ne!(python("df = 1\n"), python("df = 1 # one\n"));
}

#[test]
fn mg_req_1204_only_the_form_of_the_code_keeps_its_hashes() {
    assert_form_only(&RealSqlParser::new());
    assert_python_text();
}

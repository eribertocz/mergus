//! The labels of the columns whose stored names the parse does not give: those of a repeated
//! name (MG-REQ-0639), and those of a model that is not followed (MG-REQ-1036.2).

use std::collections::BTreeSet;

use mergus_security::{ModelPii, PiiLabel, TableLabels, gold_gate};
use serde_json::{Value, json};

use super::{RAW, labels, model, set};

/// A raw table without labels, whose columns the parse does not know.
const SITES: &str = "raw.erp__sites";

/// Every column of two tables: either may give the `email` that is stored as `email_1`.
const BOTH: &str = "SELECT * FROM raw.erp__customers, raw.erp__sites";

/// The labels of the last of `models`, each its name, its input, its code and its `pii` option.
fn last(models: &[(&'static str, &[&str], &str, Value)]) -> TableLabels {
    let project: Vec<_> = models
        .iter()
        .map(|(name, inputs, sql, pii)| model(name, inputs, sql, pii.clone()))
        .collect();
    labels(&project).remove(models.last().unwrap().0).unwrap()
}

/// The labels of the model whose code is `sql`.
fn of(sql: &str) -> TableLabels {
    last(&[("m", &[RAW, SITES], sql, Value::Null)])
}

#[test]
fn mg_req_1035_a_numbered_column_takes_the_labels_of_its_name() {
    let table = of(BOTH);
    for (column, expected) in [
        ("email", set(&[PiiLabel::Pii])),
        ("email_1", set(&[PiiLabel::Pii])),
        ("EMAIL_12", set(&[PiiLabel::Pii])),
        // The second `email_1` of the output.
        ("email_1_1", set(&[PiiLabel::Pii])),
        ("tax_id_1", set(&[PiiLabel::Pseudonymized])),
        ("id_1", set(&[])),
        ("email_", set(&[])),
        ("email_x", set(&[])),
    ] {
        assert_eq!(table.of(column), expected, "{column}");
        // Its parse names `email`, and no other.
        let numbered = column != "email" && !expected.is_empty();
        assert_eq!(table.may_number(column), numbered, "{column}");
    }
    // A column its parse names is no numbered one.
    let named = of("SELECT 1 AS email_1, * FROM raw.erp__customers, raw.erp__sites");
    assert!(!named.may_number("email_1"));
}

#[test]
fn mg_req_1035_a_name_that_one_column_has_is_not_numbered() {
    for sql in [
        "SELECT * FROM raw.erp__customers",
        "SELECT email, id, 1 AS n FROM raw.erp__customers",
        "SELECT * EXCLUDE (email), email FROM raw.erp__customers",
    ] {
        let table = of(sql);
        assert_eq!(table.of("email"), set(&[PiiLabel::Pii]), "{sql}");
        assert_eq!(table.of("email_1"), set(&[]), "{sql}");
        assert!(!table.may_number("email_1"), "{sql}");
    }
}

#[test]
fn mg_req_1035_4_a_star_passes_the_numbered_columns_and_what_cleared_them() {
    let none = json!({ "email_1": { "none": true, "reason": "of a site" } });
    let over = |pii: Value| {
        last(&[
            ("below", &[RAW, SITES], BOTH, pii),
            ("above", &["below"], "SELECT * FROM below", Value::Null),
        ])
    };
    let kept = over(Value::Null);
    assert_eq!(kept.of("email_1"), set(&[PiiLabel::Pii]));
    let cleared = over(none);
    assert_eq!(cleared.of("email_1"), set(&[]));
    assert_eq!(cleared.of("email_2"), set(&[PiiLabel::Pii]));
}

#[test]
fn mg_req_1036_2_the_error_names_the_part_that_is_not_followed() {
    let message = |table: &TableLabels| {
        assert!(!table.is_resolved());
        let columns = BTreeSet::from(["doc".to_owned()]);
        let errors = gold_gate("m", table, &ModelPii::default(), &columns);
        assert_eq!(errors.len(), 1);
        errors[0].message.clone()
    };
    let position = "SELECT #1 AS doc FROM raw.erp__customers";
    let own = message(&of(position));
    assert!(
        own.to_string()
            .contains("does not follow a position such as `#1`"),
        "{own}"
    );
    let star = "SELECT * FROM below";
    let over = message(&last(&[
        ("below", &[RAW], position, Value::Null),
        ("m", &["below"], star, Value::Null),
    ]));
    assert!(over.to_string().contains("a `*` over `below`"), "{over}");
    // One that is not followed and reads nothing personal passes nothing.
    let plain = last(&[
        (
            "below",
            &[SITES],
            "SELECT #1 AS doc FROM raw.erp__sites",
            Value::Null,
        ),
        ("m", &["below"], star, Value::Null),
    ]);
    assert!(plain.is_resolved());
}

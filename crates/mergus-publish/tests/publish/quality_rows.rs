//! The rows of the ops tables that hold each quality output (MG-REQ-0813.4, MG-REQ-0815,
//! MG-REQ-0817.1, MG-REQ-0818).

use mergus_menura::CheckKind;
use mergus_ops::LineKind;
use mergus_publish::{CheckEnded, CheckResult, CheckStatus, ColumnProfile, QualityRecord};
use mergus_quality::{Action, Examples, TestResult, volume};
use serde_json::{Map, Value, json};

/// The rows of `record`, each with its kind.
fn rows(record: QualityRecord<'_>) -> Vec<(LineKind, Value)> {
    let rows = record.rows().into_iter();
    rows.map(|(kind, row)| (kind, Value::Object(row))).collect()
}

// size: one row for each kind of record
#[test]
fn mg_req_0813_4_a_check_that_ended_is_one_row() {
    let test = TestResult {
        model: "gold.a".to_owned(),
        test: "unique".to_owned(),
        action: Action::Block,
        rule: None,
        failing_rows: 2,
        total_rows: 9,
        examples: Examples::NoKey,
    };
    let check = CheckResult {
        check_id: "keys".to_owned(),
        target: "gold.b".to_owned(),
        kind: CheckKind::KeyUniqueness,
        definition_hash: "sha256:0".to_owned(),
        sources: Vec::new(),
        status: CheckStatus::Failed,
        failing_rows: 3,
    };
    let monitor = volume("gold.c", Some(100), &[10, 10, 10, 10, 10, 10, 10]);
    for (record, kind, [model, test, status], failing_rows, measured) in [
        (
            QualityRecord::Test(&test),
            "test",
            ["gold.a", "unique", "failed"],
            2,
            None,
        ),
        (
            QualityRecord::Integrity(&check),
            "integrity",
            ["gold.b", "keys", "failed"],
            3,
            None,
        ),
        (
            QualityRecord::Monitor(&monitor),
            "monitor",
            ["gold.c", "volume", "warned"],
            1,
            Some(100),
        ),
    ] {
        let ended = CheckEnded {
            model,
            test,
            status,
            failing_rows,
        };
        assert_eq!(record.ended(), Some(ended));
        let row = json!({
            "model": model,
            "test": test,
            "kind": kind,
            "status": status,
            "failing_rows": failing_rows,
            "measured": measured,
        });
        assert_eq!(rows(record), [(LineKind::Quality, row)]);
    }
}

#[test]
fn mg_req_0815_the_failing_rows_and_the_profiles_are_rows() {
    let sample = [1, 2].map(|id| Map::from_iter([("id".to_owned(), json!(id))]));
    let failing = QualityRecord::FailingRows {
        model: "gold.a",
        test: "unique",
        rows: &sample,
    };
    assert_eq!(failing.ended(), None);
    let row = |number: i64| {
        let row = json!({ "model": "gold.a", "test": "unique", "row_number": number,
                          "row": { "id": number } });
        (LineKind::FailingRow, row)
    };
    assert_eq!(rows(failing), [row(1), row(2)]);

    let profile = ColumnProfile {
        model: "gold.a".to_owned(),
        column: "id".to_owned(),
        scope: "full",
        row_count: 4,
        null_count: 1,
        distinct_count: 3,
        min_value: Some("1".to_owned()),
        max_value: None,
    };
    let row = json!({
        "model": "gold.a",
        "column_name": "id",
        "scope": "full",
        "row_count": 4,
        "null_count": 1,
        "null_ratio": 0.25,
        "distinct_count": 3,
        "min_value": "1",
        "max_value": null,
    });
    let record = QualityRecord::Profile(&profile);
    assert_eq!(record.ended(), None);
    assert_eq!(rows(record), [(LineKind::Profile, row)]);
}

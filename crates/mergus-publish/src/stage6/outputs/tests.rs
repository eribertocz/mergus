//! What a sample of the failing rows holds.

use std::sync::Arc;

use arrow::array::{ArrayRef, RecordBatch, StringArray};
use mergus_security::{NormalForm, PiiKey, SecretString};
use serde_json::{Value, json};

use super::super::record::NoRecorder;
use super::{Outputs, sampled_value};

#[test]
fn mg_req_0815_pii_value_is_its_pseudonym() {
    let key = PiiKey::new(SecretString::from("k".repeat(32))).unwrap();
    let pseudonym = key.pseudonym(None, Some(" Ana@x.org ")).unwrap();
    assert_eq!(
        sampled_value(true, Some(&key), Some(" Ana@x.org ")),
        Value::String(pseudonym.clone())
    );
    // No normal form: the text is hashed exactly as DuckDB casts it.
    assert_ne!(
        key.pseudonym(Some(NormalForm::Email), Some(" Ana@x.org ")),
        Some(pseudonym)
    );
    assert_eq!(sampled_value(true, Some(&key), None), Value::Null);
    assert_eq!(sampled_value(true, None, Some("ana")), Value::Null);
    // A `pseudonymized` or unlabelled column keeps its text.
    assert_eq!(
        sampled_value(false, Some(&key), Some("ab")),
        Value::String("ab".into())
    );
    assert_eq!(sampled_value(false, None, None), Value::Null);
}

#[test]
fn mg_req_0815_3_a_sampled_row_has_each_column_and_its_value() {
    let outputs = Outputs {
        recorder: &NoRecorder,
        labels: None,
        pii_key: None,
        sample: 3,
        run_time: 0,
    };
    let ids: ArrayRef = Arc::new(StringArray::from(vec!["1", "2"]));
    let notes: ArrayRef = Arc::new(StringArray::from(vec![Some("a"), None]));
    let batch = RecordBatch::try_from_iter([("id", ids), ("note", notes)]).unwrap();
    let columns = ["id", "note"].map(str::to_owned);
    let found = outputs.sampled("sales", &columns, &[batch]);
    let expected = [
        json!({"id": "1", "note": "a"}),
        json!({"id": "2", "note": null}),
    ];
    assert_eq!(json!(found.unwrap()), json!(expected));
}

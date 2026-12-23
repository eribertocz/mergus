//! Tests of the plain type of each column of a result (MG-REQ-0604).

use std::sync::Arc;

use arrow::array::{
    ArrayRef, BinaryArray, BinaryViewArray, DictionaryArray, Int32Array, LargeBinaryArray,
    LargeStringArray, NullArray, StringArray, StringViewArray, Time64MicrosecondArray,
    Time64NanosecondArray, TimestampMicrosecondArray, TimestampMillisecondArray,
    TimestampNanosecondArray, TimestampSecondArray,
};
use arrow::datatypes::Int8Type;
use arrow::record_batch::RecordBatch;

use super::{decode, encode};

const LIMA: &str = "America/Lima";

/// `column` as the child sends it, once received.
fn received(column: ArrayRef) -> Result<ArrayRef, String> {
    let batch = RecordBatch::try_from_iter_with_nullable([("a", column, true)]).unwrap();
    let body = encode(&batch.schema(), Some(&batch)).unwrap();
    let (schema, batches) = decode(body).map_err(|error| error.to_string())?;
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].schema(), schema);
    // The schema alone, which a result with no rows gives, is the same.
    let alone = encode(&batch.schema(), None).unwrap();
    assert_eq!(decode(alone).unwrap(), (schema, Vec::new()));
    Ok(Arc::clone(batches[0].column(0)))
}

/// Each form of Arrow that Polars gives a value, and the one a run carries it in.
// size: one row per form, in one table
#[test]
fn mg_req_0604_1_a_result_has_the_types_a_run_carries() {
    let texts = [Some("a text longer than a view holds"), None];
    let bytes = [Some(&b"\x00\xff"[..]), None];
    let words: DictionaryArray<Int8Type> = texts.into_iter().collect();
    let forms: [(ArrayRef, ArrayRef); 11] = [
        (
            Arc::new(StringViewArray::from_iter(texts)),
            Arc::new(StringArray::from_iter(texts)),
        ),
        (
            Arc::new(LargeStringArray::from_iter(texts)),
            Arc::new(StringArray::from_iter(texts)),
        ),
        (Arc::new(words), Arc::new(StringArray::from_iter(texts))),
        (
            Arc::new(BinaryViewArray::from_iter(bytes)),
            Arc::new(BinaryArray::from_iter(bytes)),
        ),
        (
            Arc::new(LargeBinaryArray::from_iter(bytes)),
            Arc::new(BinaryArray::from_iter(bytes)),
        ),
        (
            Arc::new(Time64NanosecondArray::from(vec![
                Some(86_399_999_999_000),
                None,
            ])),
            Arc::new(Time64MicrosecondArray::from(vec![
                Some(86_399_999_999),
                None,
            ])),
        ),
        (
            Arc::new(NullArray::new(2)),
            Arc::new(Int32Array::from(vec![None, None])),
        ),
        (
            Arc::new(TimestampSecondArray::from(vec![Some(-1), None]).with_timezone(LIMA)),
            Arc::new(
                TimestampMicrosecondArray::from(vec![Some(-1_000_000), None]).with_timezone(LIMA),
            ),
        ),
        (
            Arc::new(TimestampMillisecondArray::from(vec![Some(-1), None]).with_timezone(LIMA)),
            Arc::new(TimestampMicrosecondArray::from(vec![Some(-1_000), None]).with_timezone(LIMA)),
        ),
        (
            Arc::new(TimestampNanosecondArray::from(vec![Some(-1), None]).with_timezone(LIMA)),
            Arc::new(TimestampNanosecondArray::from(vec![Some(-1), None]).with_timezone(LIMA)),
        ),
        (
            Arc::new(TimestampSecondArray::from(vec![Some(-1), None])),
            Arc::new(TimestampSecondArray::from(vec![Some(-1), None])),
        ),
    ];
    for (sent, carried) in forms {
        let sent_type = sent.data_type().clone();
        let found = received(sent).unwrap();
        assert_eq!(found.data_type(), carried.data_type(), "{sent_type}");
        assert_eq!(&found, &carried, "{sent_type}");
    }
}

/// MG-REQ-0180: a value the carried type does not hold is an error, never another value; one
/// under a null is no value.
#[test]
fn mg_req_0180_a_value_the_carried_type_does_not_hold_is_an_error() {
    let error = received(Arc::new(Time64NanosecondArray::from(vec![1_000, 1_001]))).unwrap_err();
    assert!(error.contains("nanoseconds"), "{error}");
    let valid = arrow::buffer::NullBuffer::from(vec![true, false]);
    let hidden = Time64NanosecondArray::new(vec![1_000, 1_001].into(), Some(valid));
    let found = received(Arc::new(hidden)).unwrap();
    let carried: ArrayRef = Arc::new(Time64MicrosecondArray::from(vec![Some(1), None]));
    assert_eq!(&found, &carried);
    let beyond = TimestampSecondArray::from(vec![i64::MAX]).with_timezone(LIMA);
    assert!(received(Arc::new(beyond)).is_err());
}

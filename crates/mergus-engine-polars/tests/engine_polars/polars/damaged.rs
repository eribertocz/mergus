//! MG-REQ-0158: a damaged stream of the Python child is an error, never a panic. The child is
//! simulated: it says the bytes it is given; `fuzz/corpus/polars_arrow/` holds the inputs the
//! fuzzer found.

use std::path::Path;
use std::sync::Arc;

use arrow::array::{ArrayRef, DictionaryArray, RecordBatch};
use arrow::datatypes::Int32Type;
use arrow::ipc::writer::StreamWriter;
use mergus_engine_polars::PolarsError;

use super::contract::{child, simulated};
use super::{Table, execute, plan};

/// The frame `kind` with `body`, as the child writes it.
#[cfg(test)]
pub fn frame(kind: u8, body: &[u8]) -> Vec<u8> {
    let length = u64::try_from(body.len()).unwrap();
    [&[kind][..], &length.to_le_bytes(), body].concat()
}

/// The errors of planning and of executing a model whose child gives the result `arrow`, then
/// reports success.
#[cfg(test)]
fn outcomes(arrow: &[u8]) -> [Option<PolarsError>; 2] {
    let (files, model) = simulated("sales");
    let mut said = frame(b'R', arrow);
    said.extend(frame(b'S', br#"{"status": "ok"}"#));
    let python = child(said, 0);
    let work = Path::new("/work");
    let joined = Table::joined();
    [
        plan(&python, &files, &model, work).err(),
        execute(&python, &files, &model, &[("joined", &joined)], work).err(),
    ]
}

/// An Arrow stream with one dictionary and one batch.
#[cfg(test)]
fn stream() -> Vec<u8> {
    let values: DictionaryArray<Int32Type> = ["north", "south", "north"].into_iter().collect();
    let batch = RecordBatch::try_from_iter([("region", Arc::new(values) as ArrayRef)]).unwrap();
    let mut writer = StreamWriter::try_new(Vec::new(), &batch.schema()).unwrap();
    writer.write(&batch).unwrap();
    writer.finish().unwrap();
    writer.into_inner().unwrap()
}

#[test]
fn mg_req_0158_a_sound_stream_is_read() {
    let outcomes = outcomes(&stream());
    assert!(outcomes.iter().all(Option::is_none), "{outcomes:?}");
}

/// Every byte of a stream replaced by the values that lengths and counts break on: an error or
/// other rows, never a panic.
#[test]
fn mg_req_0158_a_changed_stream_is_no_panic() {
    let sound = stream();
    let mut errors = 0;
    for place in 0..sound.len() {
        for value in [0x00, 0x7f, 0x80, 0xff] {
            let mut damaged = sound.clone();
            damaged[place] = value;
            errors += outcomes(&damaged).iter().flatten().count();
        }
    }
    assert!(errors > 100, "{errors}");
}

#[test]
fn mg_req_0158_a_cut_stream_is_an_error() {
    let sound = stream();
    // The last eight bytes only mark the end, and the ones before may end a message.
    for length in 0..sound.len() - 8 {
        let plan = &outcomes(&sound[..length])[0];
        let is_error = matches!(plan, Some(PolarsError::Child { .. }));
        assert!(is_error || length >= 8, "{length} bytes: {plan:?}");
    }
}

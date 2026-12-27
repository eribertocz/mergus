//! Tests of the Polars work of a run: its inputs and the result it stores.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch, TimestampMicrosecondArray};
use arrow::datatypes::{DataType, Field, Schema, TimeUnit};
use mergus_engine_polars::{Input, Output};
use mergus_ports::{CancelToken, FileSystem, PortError};
use mergus_sim::{SimFileSystem, SimPython};

use super::{
    Failed, PolarsModel, PolarsWork, ResultFile, StepContext, StoredResult, stored_schema,
};

/// The result of a model is a file that the next model reads.
#[test]
fn mg_req_0679_a_polars_result_is_the_input_of_the_next_model() {
    let files = SimFileSystem::new();
    let path = Path::new("/result.arrow");
    let result = || StoredResult {
        files: &files,
        path,
        writer: None,
    };
    let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, true)]));
    let ids = Arc::new(Int64Array::from(vec![1, 2]));
    let batch = RecordBatch::try_new(schema.clone(), vec![ids]).unwrap();
    let mut output = result();
    output.start(&schema).unwrap();
    output.write(&batch).unwrap();
    output.finish().unwrap();
    let input = ResultFile::new(&files, path).unwrap();
    let rows: Result<Vec<_>, _> = input.read(&[0]).unwrap().collect();
    assert_eq!(rows.unwrap(), std::slice::from_ref(&batch));

    // Without its schema no rows are written, and no file ends.
    assert!(result().write(&batch).is_err());
    assert!(result().finish().is_err());
}

/// MG-REQ-0180: a table gives an instant back in UTC; the next model reads it in the zone
/// the first one gave it, and every other column as it is.
#[test]
fn mg_req_0180_a_stored_result_is_read_in_its_zone() {
    let rows = |zone: &str| {
        let ids: ArrayRef = Arc::new(Int64Array::from(vec![1, 2]));
        let at = TimestampMicrosecondArray::from(vec![Some(1_700_000_000_000_000), None]);
        let at: ArrayRef = Arc::new(at.with_timezone(zone));
        RecordBatch::try_from_iter_with_nullable([("id", ids, true), ("at", at, true)]).unwrap()
    };
    let files = SimFileSystem::new();
    let path = Path::new("/result.arrow");
    let (stored, planned) = (rows("UTC"), rows("America/Lima"));
    let mut output = StoredResult {
        files: &files,
        path,
        writer: None,
    };
    output.start(&stored.schema()).unwrap();
    output.write(&stored).unwrap();
    output.finish().unwrap();
    let input = ResultFile::new(&files, path).unwrap();
    let input = input.planned_as(&planned.schema());
    assert_eq!(input.schema(), planned.schema());
    let read: Result<Vec<_>, _> = input.read(&[0, 1]).unwrap().collect();
    assert_eq!(read.unwrap(), [planned]);

    // Only the zone is another: with another unit the values would be other instants.
    let unit = DataType::Timestamp(TimeUnit::Millisecond, Some("America/Lima".into()));
    let other = Schema::new(vec![Field::new("at", unit, true)]);
    let input = ResultFile::new(&files, path).unwrap().planned_as(&other);
    assert_eq!(input.schema(), stored.schema());
}

/// MG-REQ-0153.4: an input that cannot be read keeps its kind and names its file.
#[test]
fn mg_req_0153_an_input_that_is_missing_or_damaged_keeps_its_kind() {
    let files = SimFileSystem::new();
    let path = PathBuf::from("/stg.arrow");
    let work = PolarsWork {
        python: &SimPython::new(),
        files: &files,
        model: PolarsModel {
            name: "orders".to_owned(),
            module: PathBuf::from("/orders.py"),
            lib: PathBuf::from("/lib"),
            steps: Vec::new(),
        },
        schemas: BTreeMap::from([("stg".to_owned(), Arc::new(Schema::empty()))]),
        raw: BTreeMap::new(),
    };
    let failure = |inputs: &BTreeMap<String, PathBuf>| {
        let context = StepContext {
            model: "orders",
            inputs,
            output: Path::new("/result.arrow"),
            scratch: Path::new("/scratch"),
            cancel: &CancelToken::new(),
            raw_snapshot: None,
            session: None,
        };
        work.inputs(&context, &Failed::default()).err().unwrap()
    };
    assert_eq!(failure(&BTreeMap::new()).code, None);
    let inputs = BTreeMap::from([("stg".to_owned(), path.clone())]);
    let missing = failure(&inputs);
    assert_eq!(missing.code, Some("MG-0108"));
    assert!(
        missing.message.to_string().contains("/stg.arrow"),
        "{missing:?}"
    );
    files.write(&path, b"no rows").unwrap();
    assert_eq!(failure(&inputs).code, Some("MG-0109"));
    let opened = ResultFile::new(&files, &path).err();
    assert!(matches!(opened, Some(PortError::Undecodable(_))));
}

#[test]
fn mg_req_0639_a_polars_result_is_stored_under_numbered_names() {
    let schema = Schema::new(vec![
        Field::new("nombre", DataType::Utf8, true),
        Field::new("Nombre", DataType::Int64, false),
        Field::new("id", DataType::Int64, true),
    ]);
    let stored = stored_schema(&schema);
    let names: Vec<&str> = stored.fields().iter().map(|f| f.name().as_str()).collect();
    assert_eq!(names, ["nombre", "Nombre_1", "id"]);
    assert_eq!(stored.field(1).data_type(), &DataType::Int64);
    assert!(!stored.field(1).is_nullable());
}

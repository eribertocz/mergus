//! Tests of the Polars work of a run: its inputs and the result it stores.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{
    ArrayRef, AsArray, Decimal128Array, Int32Array, Int64Array, RecordBatch,
    TimestampMicrosecondArray,
};
use arrow::datatypes::{DataType, Decimal128Type, Field, Int64Type, Schema, TimeUnit};
use mergus_contracts::Text;
use mergus_engine_polars::{Input, Output, PolarsError, StepFailure as Raised};
use mergus_ports::{CancelToken, FileSystem, PortError};
use mergus_sim::{SimFileSystem, SimPython};

use super::{Failed, PolarsModel, PolarsWork, ResultFile, StepContext, StoredResult};

/// The result of a model is a file that the next model reads.
#[test]
fn mg_req_0679_a_polars_result_is_the_input_of_the_next_model() {
    let files = SimFileSystem::new();
    let path = Path::new("/result.arrow");
    let result = || StoredResult {
        files: &files,
        path,
        declared: None,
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
        declared: None,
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
        output: None,
        personal: false,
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

/// MG-REQ-1038.2: what Python says of a model that may read personal data is not told: its values may
/// be in it. The code of the failure stays.
#[test]
fn mg_req_1038_2_what_python_says_of_personal_data_is_not_told() {
    let (files, python) = (SimFileSystem::new(), SimPython::new());
    let said = |personal, error: &PolarsError| {
        let work = PolarsWork {
            python: &python,
            files: &files,
            model: PolarsModel {
                name: "orders".to_owned(),
                module: PathBuf::from("/orders.py"),
                lib: PathBuf::from("/lib"),
                steps: Vec::new(),
            },
            schemas: BTreeMap::new(),
            raw: BTreeMap::new(),
            output: None,
            personal,
        };
        let failure = work.failure(error);
        (failure.code, failure.message.to_string().contains("ana"))
    };
    let step = PolarsError::StepFailed {
        model: "orders".to_owned(),
        step: "orders".to_owned(),
        failure: Raised::Exception {
            kind: "ValueError".to_owned(),
            message: "ana is not a number".to_owned(),
        },
    };
    let child = PolarsError::Child {
        model: "orders".to_owned(),
        reason: Text::verbatim("ana is not a number"),
    };
    let load = PolarsError::LoadFailed {
        model: "orders".to_owned(),
        file: "/orders.py".to_owned(),
        kind: "NameError".to_owned(),
        message: "ana is not defined".to_owned(),
    };
    for (error, code, told) in [
        (&step, Some("MG-0627"), false),
        (&child, None, false),
        (&load, Some("MG-0628"), true),
    ] {
        assert_eq!(said(true, error), (code, told), "{error}");
        assert_eq!(said(false, error), (code, true), "{error}");
    }
}

/// A result is written with the declared columns, in their order and their types, whatever order
/// and capitals the steps give them (MG-REQ-0604.4).
#[test]
fn mg_req_0604_a_polars_result_has_the_declared_columns() {
    let declared = Arc::new(Schema::new(vec![
        Field::new("Año", DataType::Int64, true),
        Field::new("total", DataType::Decimal128(18, 2), true),
    ]));
    let total: ArrayRef = Arc::new(
        Decimal128Array::from(vec![150])
            .with_precision_and_scale(5, 2)
            .unwrap(),
    );
    let year: ArrayRef = Arc::new(Int32Array::from(vec![2026]));
    let given = RecordBatch::try_from_iter([("total", total), ("año", year)]).unwrap();
    let files = SimFileSystem::new();
    let path = Path::new("/result.arrow");
    let mut output = StoredResult {
        files: &files,
        path,
        declared: Some(declared.clone()),
        writer: None,
    };
    output.start(&given.schema()).unwrap();
    output.write(&given).unwrap();
    output.finish().unwrap();
    let input = ResultFile::new(&files, path).unwrap();
    assert_eq!(input.schema(), declared);
    let read: Vec<RecordBatch> = input.read(&[0, 1]).unwrap().map(Result::unwrap).collect();
    let year = read[0].column(0).as_primitive::<Int64Type>().value(0);
    let total = read[0].column(1).as_primitive::<Decimal128Type>().value(0);
    assert_eq!((year, total), (2026, 150));

    // A value that does not fit is an error, and not a NULL.
    let narrow = Schema::new(vec![Field::new("año", DataType::Int8, true)]);
    let mut output = StoredResult {
        files: &files,
        path,
        declared: Some(Arc::new(narrow)),
        writer: None,
    };
    output.start(&given.schema()).unwrap();
    assert!(output.write(&given).is_err());
}

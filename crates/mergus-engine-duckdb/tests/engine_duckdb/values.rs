//! MG-REQ-0134.1: DuckDB failing on a value while it computes the rows of a model is an error
//! of the model's SQL, on the real DuckDB and with both transports.

use std::sync::Arc;

use arrow::datatypes::{DataType, Field, Schema};
use mergus_engine_duckdb::{Boundary, EngineError, Segment, Table, Transport, run_segment};
use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{CancelToken, FileSystem, sql};

#[test]
fn mg_req_0134_a_value_the_sql_cannot_convert_is_mg_0708() {
    for (transport, file) in [
        (Transport::SharedMemory, "amounts.arrow"),
        (Transport::Parquet, "amounts.parquet"),
    ] {
        let dir = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "values");
        let path = dir.join(file);
        let segment = Segment {
            // The types are right: DuckDB fails only once it reads the third row.
            sql: sql!("SELECT value::BIGINT AS id FROM (VALUES ('1'), ('2'), ('x')) AS v (value)"),
            params: Vec::new(),
            macros: Vec::new(),
            catalogs: Vec::new(),
            snapshot: None,
            duckdb_files: Vec::new(),
            postgres: Vec::new(),
            in_place: Vec::new(),
            inputs: Vec::new(),
            output: Table {
                name: "amounts".to_owned(),
                schema: Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, true)])),
                boundary: Boundary {
                    transport,
                    path: path.clone(),
                },
            },
        };
        let database = RealDatabase::new(&dir.join("cache"));
        let error =
            run_segment(&database, &RealFileSystem, &segment, &CancelToken::new()).unwrap_err();
        assert_eq!(error.code(), Some("MG-0708"), "{error}");
        let EngineError::Sql { model, message } = &error else {
            panic!("not a failure of the SQL: {error}");
        };
        assert_eq!(model, "amounts");
        assert!(
            message.to_string().contains("Conversion Error: "),
            "{message}"
        );
        assert!(message.to_string().contains("'x'"), "{message}");
        assert!(!RealFileSystem.exists(&path).unwrap());
    }
}

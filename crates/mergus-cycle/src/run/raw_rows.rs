//! A raw table, a seed or a table read in place, as the input of a Polars step: DuckDB alone
//! reads the stores, in a session that attaches them read-only at the run's snapshot of raw
//! (MG-REQ-0679, MG-REQ-0704), and only the columns the plan of the step reads leave it, a
//! batch at a time and in no file (MG-REQ-0679.3).

use mergus_contracts::text;
use std::cell::RefCell;
use std::sync::Arc;

use arrow::datatypes::SchemaRef;
use mergus_engine_duckdb::{EngineError, Segment, read_segment};
use mergus_engine_polars::{Input, Rows};
use mergus_plan::StepFailure;
use mergus_ports::{Database, Message, PortError, SqlText, quote_identifier, sql};

use super::{SqlWork, StepContext};

/// Why the rows of an input could not be read, first: the exchange with the child carries a
/// failure of a port, which has not the code nor the words of the engine.
#[derive(Default)]
pub(super) struct Failed(RefCell<Option<StepFailure>>);

impl Failed {
    /// The first failure, once.
    pub(super) fn take(&self) -> Option<StepFailure> {
        self.0.take()
    }

    /// Keeps `failure` unless there is one, and gives what stops the exchange.
    fn keep(&self, failure: StepFailure) -> PortError {
        let stopped = PortError::Failed(Message::said(&failure.message));
        self.0.borrow_mut().get_or_insert(failure);
        stopped
    }
}

/// The rows of the segment of a [`SqlWork`], read again from the first at each reading.
pub(super) struct RawRows<'c> {
    /// The input, as errors name it.
    name: &'c str,
    work: &'c SqlWork<'c>,
    context: &'c StepContext<'c>,
    segment: Segment,
    failed: &'c Failed,
}

impl<'c> RawRows<'c> {
    /// The rows of `work`, the input `name` of the step of `context`.
    ///
    /// # Errors
    ///
    /// Fails with what `context` lacks for `work`.
    pub(super) fn new(
        name: &'c str,
        work: &'c SqlWork<'c>,
        context: &'c StepContext<'c>,
        failed: &'c Failed,
    ) -> Result<Self, StepFailure> {
        let mut segment = work.segment(context)?;
        name.clone_into(&mut segment.output.name);
        Ok(Self {
            name,
            work,
            context,
            segment,
            failed,
        })
    }

    /// The segment with only the columns at the places `columns` of its output, in that order.
    fn projected(&self, columns: &[usize]) -> Result<Segment, PortError> {
        let mut segment = self.segment.clone();
        let schema = segment.output.schema.project(columns);
        let schema = schema.map_err(|error| PortError::Failed(Message::said(error)))?;
        let names = schema.fields().iter();
        let names = names.map(|field| quote_identifier(field.name()));
        segment.sql = sql!(
            "SELECT {names} FROM ({read})",
            names = SqlText::join(names, &sql!(", ")),
            read = segment.sql
        );
        segment.output.schema = Arc::new(schema);
        Ok(segment)
    }

    /// What stops the exchange because of `error`, which [`Failed`] keeps; a cancellation is no
    /// failure.
    fn stopped(&self, error: &EngineError) -> PortError {
        if matches!(error, EngineError::Cancelled) {
            return PortError::Cancelled;
        }
        let mut failure = self.work.failure(self.context, error);
        failure.message = text!(
            "cycle-model-input",
            model = self.context.model,
            input = self.name,
            message = &failure.message
        );
        self.failed.keep(failure)
    }
}

impl Input for RawRows<'_> {
    fn schema(&self) -> SchemaRef {
        self.segment.output.schema.clone()
    }

    fn read(&self, columns: &[usize]) -> Result<Rows<'_>, PortError> {
        let segment = self.projected(columns)?;
        let read = |database: &dyn Database| {
            read_segment(database, self.work.files, segment, self.context.cancel)
        };
        let rows = self
            .context
            .on(self.work.database, read)
            .map_err(|error| self.stopped(&error))?;
        Ok(Box::new(
            rows.map(|batch| batch.map_err(|error| self.stopped(&error))),
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::io::Cursor;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use arrow::array::{AsArray, RecordBatch};
    use arrow::datatypes::{DataType, Field, Int64Type, Schema};
    use arrow::ipc::reader::FileReader;
    use mergus_engine_duckdb::read_segment;
    use mergus_engine_polars::Input;
    use mergus_load::SqlCatalog;
    use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
    use mergus_ports::{
        CancelToken, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess,
        DuckLakeCatalog, Environment, Extension, FileSystem, PortError, sql,
    };

    use super::{Failed, RawRows};
    use crate::run::{InPlace, ModelWork, SqlWork, StepContext};

    /// What `run` gives with a session attached to raw for writing, closed when this returns:
    /// Windows keeps a file a session opened for writing locked against any other.
    fn writing<T>(
        database: &RealDatabase,
        catalog: &SqlCatalog,
        run: impl FnOnce(&mut dyn DatabaseConnection) -> T,
    ) -> T {
        let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
        let access = DuckLakeAccess {
            read_only: false,
            snapshot: None,
        };
        session.attach_ducklake(&catalog.catalog, &access).unwrap();
        run(session.as_mut())
    }

    /// Raw with the table `orders` of the ids 1 and 2, on real files that no session holds: its
    /// directory, its catalog and the database. `None` skips the test when the extensions of
    /// DuckDB are not cached and cannot be downloaded, unless `CI` is set: then it fails.
    fn raw(name: &str) -> Option<(PathBuf, SqlCatalog, RealDatabase)> {
        let in_ci = RealEnvironment.var("CI").is_some();
        let Some(cache) = RealEnvironment.cache_dir() else {
            assert!(!in_ci, "no user cache directory in CI");
            return None;
        };
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp")
            .join(format!("raw-rows-{name}"));
        let _ = RealFileSystem.remove_dir_all(&root);
        RealFileSystem.create_dir_all(&root.join("data")).unwrap();
        let database = RealDatabase::new(&cache);
        let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
        for extension in [Extension::DuckLake, Extension::Httpfs] {
            match session.load_extension(extension) {
                Ok(()) => {}
                Err(PortError::ExtensionUnavailable { .. }) if !in_ci => return None,
                Err(error) => panic!("{error}"),
            }
        }
        let catalog = DuckLakeCatalog {
            alias: "raw".to_owned(),
            metadata: root.join("raw.ducklake").display().to_string(),
            data_path: format!("{}/", root.join("data").display()),
            encrypted: false,
            writer: None,
        };
        drop(session);
        let named = SqlCatalog {
            catalog,
            name: "raw.ducklake".to_owned(),
            snapshot: None,
        };
        let create = sql!(
            "CREATE TABLE raw.orders AS SELECT range + 1 AS id, 'a' AS note, \
             DATE '2026-01-01' AS day FROM range(2)"
        );
        writing(&database, &named, |session| session.execute(&create, &[])).unwrap();
        Some((root, named, database))
    }

    /// The work that reads every column of `raw.orders`.
    fn orders<'a>(database: &'a dyn Database, catalog: &SqlCatalog) -> SqlWork<'a> {
        SqlWork {
            database,
            files: &RealFileSystem,
            sql: sql!("SELECT * FROM raw.orders"),
            shaped: None,
            path: None,
            personal: false,
            reads: Vec::new(),
            inputs: Vec::new(),
            catalogs: vec![catalog.clone()],
            in_place: InPlace::default(),
            output: Arc::new(Schema::new(vec![
                Field::new("id", DataType::Int64, true),
                Field::new("note", DataType::Utf8, true),
                Field::new("day", DataType::Date32, true),
            ])),
        }
    }

    fn latest(session: &mut dyn DatabaseConnection) -> i64 {
        let newest = sql!("SELECT max(snapshot_id) FROM ducklake_snapshots('raw')");
        let batches = session.query_arrow(&newest, &[]).unwrap();
        batches[0].column(0).as_primitive::<Int64Type>().value(0)
    }

    /// The ids of the first column of `batches`, sorted.
    fn ids(batches: &[RecordBatch]) -> Vec<i64> {
        let mut ids: Vec<i64> = batches
            .iter()
            .flat_map(|batch| {
                batch
                    .column(0)
                    .as_primitive::<Int64Type>()
                    .values()
                    .to_vec()
            })
            .collect();
        ids.sort_unstable();
        ids
    }

    /// MG-REQ-0704: in one run, a `.sql` and a `.py` model that read raw read the same snapshot,
    /// whatever was committed since.
    #[test]
    fn mg_req_0704_both_languages_read_raw_at_the_snapshot_of_the_run() {
        let Some((root, catalog, database)) = raw("snapshot") else {
            return;
        };
        let insert = sql!("INSERT INTO raw.orders VALUES (3, 'b', NULL)");
        let (taken, newest) = writing(&database, &catalog, |session| {
            let taken = latest(session);
            session.execute(&insert, &[]).unwrap();
            (taken, latest(session))
        });
        let work = orders(&database, &catalog);
        for (snapshot, expected) in [(taken, vec![1, 2]), (newest, vec![1, 2, 3])] {
            let output = root.join("result.arrow");
            let context = StepContext {
                model: "stg",
                inputs: &BTreeMap::new(),
                output: &output,
                scratch: Path::new("."),
                cancel: &CancelToken::new(),
                raw_snapshot: Some(snapshot),
                session: None,
            };
            work.run(&context).unwrap();
            let bytes = RealFileSystem.read(&output).unwrap();
            let sql: Result<Vec<_>, _> = FileReader::try_new(Cursor::new(bytes), None)
                .unwrap()
                .collect();
            assert_eq!(ids(&sql.unwrap()), expected);
            RealFileSystem.remove_file(&output).unwrap();

            let failed = Failed::default();
            let rows = RawRows::new("raw.orders", &work, &context, &failed).unwrap();
            let polars: Result<Vec<_>, _> = rows.read(&[0]).unwrap().collect();
            assert_eq!(ids(&polars.unwrap()), expected);
            // The transfer writes no file.
            assert!(!RealFileSystem.exists(&output).unwrap());
        }
    }

    /// MG-REQ-0679.3: a reading has the columns asked for alone, in their order, and its session
    /// cannot write to raw.
    #[test]
    fn mg_req_0679_a_reading_of_raw_has_only_its_columns_and_cannot_write() {
        let Some((root, catalog, database)) = raw("columns") else {
            return;
        };
        let work = orders(&database, &catalog);
        let output = root.join("result.arrow");
        let context = StepContext {
            model: "stg",
            inputs: &BTreeMap::new(),
            output: &output,
            scratch: Path::new("."),
            cancel: &CancelToken::new(),
            raw_snapshot: None,
            session: None,
        };
        let failed = Failed::default();
        let rows = RawRows::new("raw.orders", &work, &context, &failed).unwrap();
        assert_eq!(rows.schema(), work.output);
        let read = rows.projected(&[2, 0]).unwrap();
        assert_eq!(
            read.sql.as_str(),
            "SELECT \"day\", \"id\" FROM (SELECT * FROM raw.orders)"
        );
        let batches: Result<Vec<_>, _> = rows.read(&[2, 0]).unwrap().collect();
        let batches = batches.unwrap();
        assert!(!batches.is_empty());
        for batch in &batches {
            let schema = batch.schema();
            let names: Vec<_> = schema.fields().iter().map(|field| field.name()).collect();
            assert_eq!(names, ["day", "id"]);
        }
        assert!(failed.take().is_none());

        let mut segment = rows.projected(&[0]).unwrap();
        segment.sql = sql!("INSERT INTO raw.orders VALUES (9, 'z', NULL) RETURNING id");
        let written = read_segment(&database, &RealFileSystem, segment, context.cancel)
            .and_then(|rows| rows.collect::<Result<Vec<_>, _>>());
        assert!(written.is_err());
        let count = writing(&database, &catalog, |session| {
            session.query_arrow(&sql!("SELECT count(*) FROM raw.orders"), &[])
        });
        assert_eq!(ids(&count.unwrap()), [2]);
    }

    /// A failure of the engine reaches the user with its code, naming the model and the input,
    /// and without the connection of the catalog; a cancellation is no failure.
    #[test]
    fn mg_req_0614_a_raw_table_that_cannot_be_read_says_why() {
        let Some((root, catalog, database)) = raw("failure") else {
            return;
        };
        let mut work = orders(&database, &catalog);
        work.sql = sql!("SELECT * FROM raw.missing");
        let (output, cancel) = (root.join("result.arrow"), CancelToken::new());
        let context = StepContext {
            model: "stg",
            inputs: &BTreeMap::new(),
            output: &output,
            scratch: Path::new("."),
            cancel: &cancel,
            raw_snapshot: None,
            session: None,
        };
        let failed = Failed::default();
        let rows = RawRows::new("raw.missing", &work, &context, &failed).unwrap();
        assert!(rows.read(&[0]).is_err());
        let failure = failed.take().unwrap();
        assert_eq!(
            (failure.name.as_str(), failure.code),
            ("stg", Some("MG-0708"))
        );
        let named = "model `stg`, input `raw.missing`: ";
        assert!(
            failure.message.to_string().starts_with(named),
            "{failure:?}"
        );
        assert!(!failure.message.to_string().contains(root.to_str().unwrap()));
        cancel.cancel();
        assert!(matches!(rows.read(&[0]).err(), Some(PortError::Cancelled)));
        assert!(failed.take().is_none());
    }
}

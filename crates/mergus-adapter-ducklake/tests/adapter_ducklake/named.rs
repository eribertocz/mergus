//! The names of the tables of a store for the readers that use no manifest (MG-REQ-0544.1), and the
//! transactions that meet other writers (MG-REQ-0532.4).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use arrow::array::{ArrayRef, AsArray, Int64Array, RecordBatch, RecordBatchIterator, StringArray};
use arrow::datatypes::Int64Type;
use mergus_adapter::{AdapterError, BatchStream, StorageAdapter as _, VersionRef, WriteMode};
use mergus_adapter_ducklake::{DuckLakeAdapter, DuckLakeSession, IntermediateTables, store_code};
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog,
    Environment as _, Extension, FileSystem as _, LoadedExtension, PortError, SqlText, SqlValue,
    sql,
};

use crate::real::{open, scratch};

/// The name of a published table, and those of two tables that Mergus made for it.
const NAME: &str = "gold.shop.sales";
const FIRST: &str = "gold.shop.sales__0a1b";
const SECOND: &str = "gold.shop.sales__2c3d";

/// A store in SQLite in a new folder.
pub fn store() -> DuckLakeCatalog {
    let folder = scratch();
    RealFileSystem.create_dir_all(&folder).unwrap();
    DuckLakeCatalog {
        alias: "lake".to_owned(),
        metadata: format!("sqlite:{}", folder.join("catalog.sqlite").display()),
        data_path: format!("{}/", folder.join("data").display()),
        encrypted: false,
        writer: None,
    }
}

/// One row with the number `id` and the text `text`.
pub fn row(id: i64, text: &str) -> BatchStream {
    let ids: ArrayRef = Arc::new(Int64Array::from(vec![id]));
    let texts: ArrayRef = Arc::new(StringArray::from(vec![Some(text)]));
    let batch =
        RecordBatch::try_from_iter_with_nullable([("id", ids, true), ("text", texts, true)]);
    let batch = batch.unwrap();
    let schema = batch.schema();
    Box::new(RecordBatchIterator::new([Ok(batch)], schema))
}

/// The database of the adapters of [`open`].
fn database() -> RealDatabase {
    RealDatabase::new(&RealEnvironment.cache_dir().unwrap())
}

/// The ids that a reader finds in `gold."shop.sales"`, of the store `catalog`; `None` without it.
fn read(catalog: &DuckLakeCatalog) -> Option<Vec<i64>> {
    let mut session = database().connect(&DatabaseLocation::InMemory).unwrap();
    session
        .attach_ducklake(catalog, &DuckLakeAccess::default())
        .unwrap();
    let query = sql!("SELECT id FROM lake.gold.\"shop.sales\" ORDER BY id");
    let rows = session.query_arrow(&query, &[]).ok()?;
    let ids = rows
        .iter()
        .flat_map(|batch| batch.column(0).as_primitive::<Int64Type>().values());
    Some(ids.copied().collect())
}

/// Writes `row` in `table` and names it as `named` says, in one version.
fn written(
    adapter: &mut DuckLakeAdapter,
    table: &str,
    id: i64,
    named: Option<Option<&VersionRef>>,
) -> VersionRef {
    adapter
        .write(table, WriteMode::Append, row(id, "a"))
        .unwrap();
    if let Some(version) = named {
        adapter.name_table(NAME, table, version).unwrap();
    }
    adapter.commit().unwrap()
}

#[test]
fn mg_req_0544_1_a_name_follows_the_table_that_is_published() {
    let catalog = store();
    let Some(mut adapter) = open(&catalog) else {
        return;
    };
    let tables = IntermediateTables::on(adapter.session().clone());
    assert!(!tables.has_name(NAME).unwrap());
    let first = written(&mut adapter, FIRST, 1, Some(None));
    assert!(tables.has_name(NAME).unwrap());
    assert_eq!(read(&catalog), Some(vec![1]));
    // It is the table as it is after each write, until another environment publishes it.
    written(&mut adapter, FIRST, 2, Some(None));
    assert_eq!(read(&catalog), Some(vec![1, 2]));
    written(&mut adapter, FIRST, 3, None);
    assert_eq!(
        read(&catalog),
        Some(vec![1, 2]),
        "what the name published is kept"
    );
    written(&mut adapter, SECOND, 9, Some(None));
    assert_eq!(read(&catalog), Some(vec![9]));
    written(&mut adapter, FIRST, 4, None);
    assert_eq!(read(&catalog), Some(vec![9]), "it reads another table");

    // A rollback names the version of a manifest, and saying it again makes no version.
    let access = DuckLakeAccess::default();
    let session = DuckLakeSession::open(&database(), &catalog, &access).unwrap();
    let name = || session.name_tables([(NAME, FIRST, first.as_str())]);
    name().unwrap();
    assert_eq!(read(&catalog), Some(vec![1]));
    let versions = adapter.latest().unwrap();
    name().unwrap();
    assert_eq!(adapter.latest().unwrap(), versions);
    // A table with its own name needs no other one.
    session
        .name_tables([(FIRST, FIRST, first.as_str())])
        .unwrap();
    assert_eq!(adapter.latest().unwrap(), versions);
}

/// A commit that names one table keeps what another environment published of the other one.
#[test]
fn mg_req_0544_1_a_name_keeps_its_rows_while_another_one_moves() {
    let catalog = store();
    let Some(mut adapter) = open(&catalog) else {
        return;
    };
    written(&mut adapter, FIRST, 1, Some(None));
    let mut write = |table: &str, id| {
        let done = adapter.write(table, WriteMode::Append, row(id, "a"));
        done.unwrap();
    };
    write(FIRST, 2);
    write("gold.shop.orders__4e5f", 3);
    let (name, table) = ("gold.shop.orders", "gold.shop.orders__4e5f");
    adapter.name_table(name, table, None).unwrap();
    adapter.commit().unwrap();
    assert_eq!(read(&catalog), Some(vec![1]));
}

/// MG-REQ-0532.5: a view of a person keeps its text, and the failure names it.
#[test]
fn mg_req_0532_5_a_view_of_a_person_is_not_replaced() {
    let catalog = store();
    let Some(mut adapter) = open(&catalog) else {
        return;
    };
    written(&mut adapter, FIRST, 1, None);
    let view = sql!("CREATE VIEW lake.gold.\"shop.sales\" AS SELECT 7::BIGINT AS id");
    let access = DuckLakeAccess::default();
    let session = DuckLakeSession::open(&database(), &catalog, &access).unwrap();
    session.connection().execute(&view, &[]).unwrap();
    let error = session.name_tables([(NAME, FIRST, "1")]).unwrap_err();
    assert!(error.to_string().contains(NAME), "{error}");
    assert_eq!(read(&catalog), Some(vec![7]));
}

/// MG-REQ-0542.1: what a load that failed wrote and named is in no later commit.
#[test]
fn mg_req_0542_1_what_is_discarded_is_not_committed() {
    let catalog = store();
    let Some(mut adapter) = open(&catalog) else {
        return;
    };
    adapter
        .write(FIRST, WriteMode::Append, row(1, "a"))
        .unwrap();
    adapter.name_table(NAME, FIRST, None).unwrap();
    adapter.discard().unwrap();
    let version = written(&mut adapter, SECOND, 2, None);
    assert_eq!(read(&catalog), None);
    let error = adapter.read_at(FIRST, &version).err().unwrap();
    assert!(
        matches!(error, AdapterError::VersionUnavailable { .. }),
        "{error}"
    );
}

/// MG-REQ-0906.1: what the next commit puts in a table is read where it waits, until that commit.
#[test]
fn mg_req_0906_1_what_waits_for_a_commit_is_read_where_it_is() {
    let catalog = store();
    let Some(mut adapter) = open(&catalog) else {
        return;
    };
    let session = adapter.session().clone();
    assert!(session.staged(FIRST).is_none());
    adapter
        .write(FIRST, WriteMode::Append, row(7, "a"))
        .unwrap();
    let staged = session.staged(FIRST).unwrap();
    assert!(session.staged(SECOND).is_none());
    let query = sql!("SELECT id FROM {staged}", staged);
    let rows = session.connection().query_arrow(&query, &[]).unwrap();
    assert_eq!(rows[0].column(0).as_primitive::<Int64Type>().values(), &[7]);
    adapter.commit().unwrap();
    assert!(session.staged(FIRST).is_none());
}

/// A commit that changes nothing makes no version: its version is the newest one, also when it is
/// that of another writer.
#[test]
fn mg_req_0757_4_a_commit_without_changes_is_the_newest_version() {
    let catalog = store();
    let (Some(mut one), Some(mut other)) = (open(&catalog), open(&catalog)) else {
        return;
    };
    let first = written(&mut one, FIRST, 1, None);
    assert_eq!(one.commit().unwrap(), first);
    let second = written(&mut other, SECOND, 2, None);
    assert_ne!(first, second);
    assert_eq!(one.commit().unwrap(), second);
}

/// The texts of a column are read once each, at the version asked.
#[test]
fn mg_req_0711_1_the_values_of_a_column_are_read_once() {
    let catalog = store();
    let Some(mut adapter) = open(&catalog) else {
        return;
    };
    let mut versions = Vec::new();
    for (id, text) in [(1, "a"), (2, "b"), (3, "a")] {
        adapter
            .write(FIRST, WriteMode::Append, row(id, text))
            .unwrap();
        versions.push(adapter.commit().unwrap());
    }
    let distinct = |table: &str, version: &VersionRef| adapter.distinct(table, "text", version);
    let texts = |version: &VersionRef| -> Vec<String> {
        distinct(FIRST, version).unwrap().into_iter().collect()
    };
    assert_eq!(texts(&versions[2]), ["a", "b"]);
    assert_eq!(texts(&versions[0]), ["a"]);
    let error = distinct(SECOND, &versions[2]).unwrap_err();
    assert!(
        matches!(error, AdapterError::VersionUnavailable { .. }),
        "{error}"
    );
}

/// A session whose commits fail, as when other writers are there, or as when the disk is full.
struct Busy {
    /// How many commits fail.
    fails: usize,
    commits: Arc<AtomicUsize>,
    is_contended: bool,
}

impl DatabaseConnection for Busy {
    fn execute(&mut self, sql: &SqlText, _: &[SqlValue]) -> Result<usize, PortError> {
        if sql.as_str() != "COMMIT" {
            return Ok(0);
        }
        let done = self.commits.fetch_add(1, Ordering::SeqCst);
        let detail = "another writer".to_owned();
        if done >= self.fails {
            Ok(0)
        } else if self.is_contended {
            Err(PortError::Contended { detail })
        } else {
            Err(PortError::Refused {
                said: detail,
                line: None,
            })
        }
    }

    fn query_arrow(&mut self, _: &SqlText, _: &[SqlValue]) -> Result<Vec<RecordBatch>, PortError> {
        Ok(Vec::new())
    }

    fn query_arrow_each(
        &mut self,
        _: &SqlText,
        _: &[SqlValue],
        _: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        Ok(())
    }

    fn append_arrow(&mut self, _: &str, _: &RecordBatch) -> Result<(), PortError> {
        Ok(())
    }

    fn attach_ducklake(
        &mut self,
        _: &DuckLakeCatalog,
        _: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        Ok(())
    }

    fn load_extension(&mut self, _: Extension) -> Result<(), PortError> {
        Ok(())
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        Vec::new()
    }
}

/// How many commits a change makes on a session where the first `fails` ones fail, and its code.
fn tried(fails: usize, is_contended: bool) -> (usize, Option<Option<&'static str>>) {
    let commits = Arc::new(AtomicUsize::new(0));
    let busy = Busy {
        fails,
        commits: Arc::clone(&commits),
        is_contended,
    };
    let session = DuckLakeSession::on(Box::new(busy), &store());
    let done = session.name_tables([]);
    let code = done.err().map(|error| store_code(&error));
    (commits.load(Ordering::SeqCst), code)
}

#[test]
fn mg_req_0532_4_a_transaction_that_meets_others_is_tried_again() {
    assert_eq!(tried(0, true), (1, None));
    assert_eq!(tried(4, true), (5, None));
    assert_eq!(tried(9, true), (5, Some(Some("MG-0515"))));
    assert_eq!(tried(9, false), (1, Some(None)));
}

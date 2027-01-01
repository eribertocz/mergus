//! What stage 6 asks DuckDB of the candidates, the gold tables and the summaries, on the
//! real DuckDB.

use mergus_contracts::Text;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use arrow::array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use arrow::ipc::writer::FileWriter;
use mergus_adapter::VersionRef;
use mergus_adapter_ducklake::{DuckLakeSession, STORE, SqlCatalog, store_catalog};
use mergus_catalog::{CatalogStore, SchemaColumn};
use mergus_cycle::{ReadPorts, read_project};
use mergus_menura::{Check, CheckKind};
use mergus_ports::real::{
    RealClock, RealDatabase, RealEnvironment, RealFileSystem, RealRandom, RealSqlParser,
};
use mergus_ports::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog,
    Environment, FileSystem, PortError, SqlText, sql,
};
use mergus_project::ReadProject;
use mergus_sim::{SimFileSystem, SimProcess};

use super::candidate::{Rows, load, read_file};
use super::checks::ProjectChecks;
use super::documents::{gold_columns, local_columns, schema};
use super::gold::GoldLake;
use super::outputs::Outputs;
use super::place::Place;
use super::record::{MonitorHistory, NoRecorder, QualityRecord, QualityRecorder};
use super::tables::{PlanTable, Tables};
use super::{JudgedResults, PublishTarget, RunPublication, Stores};
use crate::SummaryPlan;

/// The rows of a candidate: three identifiers and two different notes, one missing.
pub(super) fn rows() -> Rows {
    let ids: ArrayRef = Arc::new(Int64Array::from(vec![1, 2, 3]));
    let notes: ArrayRef = Arc::new(StringArray::from(vec![Some("a"), None, Some("b")]));
    let batch = RecordBatch::try_from_iter([("id", ids), ("no\"te", notes)]).unwrap();
    static ROWS: OnceLock<PathBuf> = OnceLock::new();
    let path = ROWS.get_or_init(|| {
        // Each test may run in a process of its own, at the same time as the others.
        let thread = std::thread::current();
        let test = thread.name().unwrap_or_default().replace("::", "-");
        let path = scratch(&format!("stage6-rows-{test}")).join("rows.arrow");
        let file = RealFileSystem.create(&path).unwrap();
        let mut writer = FileWriter::try_new(file, &batch.schema()).unwrap();
        writer.write(&batch).unwrap();
        writer.finish().unwrap();
        path
    });
    read_file(&RealFileSystem, path).unwrap()
}

/// A new directory of the tests, for `name`.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp")
        .join(name);
    let _ = RealFileSystem.remove_dir_all(&dir);
    RealFileSystem.create_dir_all(&dir.join("data")).unwrap();
    dir
}

/// A connection of its own.
fn memory() -> Box<dyn DatabaseConnection> {
    RealDatabase::new(Path::new("unused"))
        .connect(&DatabaseLocation::InMemory)
        .unwrap()
}

// size: one store: the versions of a table that the queries under test compare
/// The gold `name`, holding `sales` with two orders at the version returned and a third
/// later; `None` outside CI when the `ducklake` extension cannot be downloaded.
pub(super) fn gold(name: &str) -> Option<(GoldLake, VersionRef)> {
    let in_ci = RealEnvironment.var("CI").is_some();
    let cache = RealEnvironment.cache_dir()?;
    let dir = scratch(name);
    let catalog = DuckLakeCatalog {
        alias: STORE.to_owned(),
        metadata: format!("sqlite:{}", dir.join("catalog.sqlite").display()),
        data_path: format!("{}/", dir.join("data").display()),
        encrypted: false,
        writer: None,
    };
    let database = RealDatabase::new(&cache);
    let mut probe = database.connect(&DatabaseLocation::InMemory).unwrap();
    match probe.attach_ducklake(&catalog, &DuckLakeAccess::default()) {
        Ok(()) => drop(probe),
        Err(error @ PortError::ExtensionUnavailable { .. }) => {
            assert!(!in_ci, "{error}");
            return None;
        }
        Err(error) => panic!("{error}"),
    }
    let session = DuckLakeSession::open(&database, &catalog, &DuckLakeAccess::default()).unwrap();
    let run = |sql: SqlText| session.connection().execute(&sql, &[]).unwrap();
    run(sql!("CREATE SCHEMA mergus_store.gold"));
    run(sql!(
        "CREATE TABLE mergus_store.gold.\"sales__1\" AS SELECT CAST(range AS BIGINT) AS id FROM range(2)"
    ));
    let batches = session
        .connection()
        .query_arrow(
            &sql!(
                "SELECT CAST(max(snapshot_id) AS VARCHAR) FROM ducklake_snapshots('mergus_store')"
            ),
            &[],
        )
        .unwrap();
    let version = arrow::array::cast::as_string_array(batches[0].column(0)).value(0);
    let version = VersionRef::new(version);
    run(sql!(
        "INSERT INTO mergus_store.gold.\"sales__1\" VALUES (7)"
    ));
    run(sql!(
        "ALTER TABLE mergus_store.gold.\"sales__1\" ADD COLUMN late DATE"
    ));
    let lake = GoldLake {
        location: dir.display().to_string(),
        data_paths: BTreeMap::new(),
        catalog,
        session,
    };
    Some((lake, version))
}

fn column(name: &str, storage_type: &str) -> SchemaColumn {
    SchemaColumn {
        name: name.to_owned(),
        storage_type: storage_type.to_owned(),
    }
}

#[test]
fn mg_req_0719_2_the_schema_describes_candidates_and_gold() {
    let mut connection = memory();
    load(connection.as_mut(), "s.orders", (&RealFileSystem, &rows())).unwrap();
    assert_eq!(
        local_columns(connection.as_mut(), "s.orders").unwrap(),
        [column("id", "BIGINT"), column("no\"te", "VARCHAR")]
    );
    let count = connection
        .query_arrow(&sql!("SELECT id FROM \"s.orders\""), &[])
        .unwrap();
    assert_eq!(count.iter().map(RecordBatch::num_rows).sum::<usize>(), 3);
    // The engine is the DuckDB that ran, without its leading `v`.
    let built = schema(connection.as_mut(), "dev", "1", &[], None).unwrap();
    let version = built.document["engine"]["version"].as_str().unwrap();
    assert!(
        version.starts_with(|c: char| c.is_ascii_digit()),
        "{version}"
    );

    let Some((lake, version)) = gold("stage6-schema") else {
        return;
    };
    let mut gold = lake.session.connection();
    let none = |_: &str| None;
    assert_eq!(
        gold_columns(
            gold.as_mut(),
            Place::own("gold.sales__1"),
            Some(&version),
            &none
        )
        .unwrap(),
        [column("id", "BIGINT")]
    );
    assert_eq!(
        gold_columns(gold.as_mut(), Place::own("gold.sales__1"), None, &none).unwrap(),
        [column("id", "BIGINT"), column("late", "DATE")]
    );
}

/// A recorder that keeps each profile as text.
#[derive(Default)]
struct Profiles(RefCell<Vec<String>>);

impl QualityRecorder for Profiles {
    fn record(&self, record: QualityRecord<'_>) -> Result<(), Text> {
        if let QualityRecord::Profile(profile) = record {
            self.0.borrow_mut().push(format!(
                "{} {} {} {} {:?} {:?}",
                profile.column,
                profile.row_count,
                profile.null_count,
                profile.distinct_count,
                profile.min_value,
                profile.max_value
            ));
        }
        Ok(())
    }

    fn history(&self, _: &str) -> MonitorHistory {
        MonitorHistory::default()
    }
}

#[test]
fn mg_req_0818_every_column_of_a_candidate_is_profiled() {
    let mut connection = memory();
    load(connection.as_mut(), "orders", (&RealFileSystem, &rows())).unwrap();
    let profiles = Profiles::default();
    let outputs = Outputs {
        recorder: &profiles,
        labels: None,
        pii_key: None,
        sample: 0,
        run_time: 0,
    };
    let count = outputs
        .profile(connection.as_mut(), "orders", &rows())
        .unwrap();
    assert_eq!(count, 3);
    assert_eq!(
        profiles.0.into_inner(),
        [
            "id 3 0 3 Some(\"1\") Some(\"3\")",
            "no\"te 3 1 2 Some(\"a\") Some(\"b\")"
        ]
    );
}

/// An empty project.
pub(super) fn project() -> ReadProject {
    let files = SimFileSystem::new();
    let root = Path::new("/p");
    files.create_dir_all(&root.join("code")).unwrap();
    files
        .write(&root.join("code/project.toml"), b"name = \"sales\"\n")
        .unwrap();
    let ports = ReadPorts {
        files: &files,
        parser: &RealSqlParser::new(),
        python: None,
        database: None,
    };
    read_project(&ports, root).unwrap()
}

/// The ports of a run of `dev` on `files` and `database`, which `judge` takes the results of,
/// given to `run`.
pub(super) fn with_ports<T>(
    (files, database): (&dyn FileSystem, &dyn Database),
    judge: &dyn Fn(&JudgedResults<'_>) -> Result<(), Text>,
    run: impl FnOnce(&RunPublication<'_>) -> T,
) -> T {
    let (cancel, clock) = (CancelToken::new(), RealClock::new());
    let ports = RunPublication {
        files,
        database,
        parser: &RealSqlParser::new(),
        process: &SimProcess::new(),
        environment_variables: &RealEnvironment,
        clock: &clock,
        adapter_clock: Arc::new(RealClock::new()),
        random: &RealRandom::new(),
        cancel: &cancel,
        run_id: "run1",
        environment: "dev",
        prod: None,
        shares_prod: false,
        source_commit: None,
        mergus_version: "0.8.0",
        work: Path::new("/p-work"),
        scratch: Path::new("unused"),
        witness: None,
        quality: &NoRecorder,
        pii_key: None,
        force_schema: None,
        lease: None,
        breaches: &BTreeMap::new(),
        older: &BTreeMap::new(),
        accepted: &std::collections::BTreeSet::new(),
        extracted: &BTreeMap::new(),
        named: &BTreeMap::new(),
        judge,
    };
    run(&ports)
}

/// Where the empty project publishes, with an Ossie model.
pub(super) fn target() -> PublishTarget {
    let read = project();
    let warehouse = read.configuration.warehouse(&read.root);
    let own = SqlCatalog {
        catalog: store_catalog(&warehouse, None).unwrap(),
        name: warehouse.catalog.name(),
        snapshot: None,
    };
    PublishTarget {
        stores: Stores {
            own,
            prod: None,
            prod_warehouse: warehouse.clone(),
        },
        warehouse,
        model: Some(PathBuf::from("unused")),
        menura: "menura".to_owned(),
    }
}

/// The checks of an empty project of `tables` in `lake`, which `judge` takes the results of,
/// given to `check`.
pub(super) fn with_checks<T>(
    lake: &GoldLake,
    tables: &Tables,
    judge: &dyn Fn(&JudgedResults<'_>) -> Result<(), Text>,
    check: impl FnOnce(&mut ProjectChecks<'_>) -> T,
) -> T {
    let database = RealDatabase::new(Path::new("unused"));
    let read = project();
    let catalog = CatalogStore::local(&RealFileSystem, Path::new(&lake.location));
    with_ports((&RealFileSystem, &database), judge, |ports| {
        check(&mut ProjectChecks::new(
            ports,
            &read,
            tables,
            lake,
            &target(),
            &catalog,
            None,
        ))
    })
}

/// The table of the model `name`, whose result is `sha256:<name>`.
pub(super) fn planned(name: &str) -> PlanTable {
    PlanTable {
        model: name.to_owned(),
        name: name.to_owned(),
        physical: format!("gold.{name}__1"),
        definition: "1".to_owned(),
        rows: Some(rows()),
        previous: None,
        copied: false,
        reused: false,
        elsewhere: false,
        fingerprint: format!("sha256:{name}"),
    }
}

#[test]
fn mg_req_0237_6_a_summary_check_reads_the_version_it_verifies() {
    let Some((lake, version)) = gold("stage6-summary") else {
        return;
    };
    let tables = Tables {
        planned: vec![planned("sales")],
        kept: Vec::new(),
        levels: BTreeMap::new(),
        crossed: BTreeSet::new(),
        lineage: BTreeMap::new(),
    };
    let plan = |sql: &str| SummaryPlan {
        check: Check {
            check_id: "sales.total".to_owned(),
            kind: CheckKind::Summary,
            target: "sales".to_owned(),
            definition_hash: "h".to_owned(),
            sql: sql.to_owned(),
            parameters: Vec::new(),
            sources: vec!["sales".to_owned()],
            build: None,
            coverage_grain: None,
            base: None,
        },
        name: "sales".to_owned(),
        base: "sales".to_owned(),
        range: None,
        built_from: Vec::new(),
    };
    with_checks(&lake, &tables, &|_| Ok(()), |checks| {
        // The third order is of a later version.
        let found = checks.run_summary_check(&version, &plan("SELECT id FROM sales"));
        assert_eq!(found.unwrap().unwrap(), 2);
        let none = plan("SELECT id FROM sales WHERE id = 7");
        let found = checks.run_summary_check(&version, &none);
        assert_eq!(found.unwrap().unwrap(), 0);
    });
}

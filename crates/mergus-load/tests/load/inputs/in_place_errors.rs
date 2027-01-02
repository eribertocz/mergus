//! The errors of a segment over a source read in place name the source, never the name it is
//! attached as, nor its connection (MG-REQ-0517.1).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use arrow::datatypes::{DataType, Field, Schema};
use mergus_cycle::{
    InPlace, InPlaceFile, InPlacePostgres, InPlaceTable, ModelWork, SqlRead, SqlWork, StepContext,
};
use mergus_plan::StepFailure;
use mergus_ports::real::RealEnvironment;
use mergus_ports::{
    CancelToken, Database, DatabaseLocation, Environment, Extension, FileSystem, PortError,
    PostgresSource, sql,
};

use crate::inputs::world::{self, World};

/// The name the source `erp` is attached as in a segment.
const ALIAS: &str = "mergus_source_erp";

/// A DuckDB file holding the table `sales`, in a new directory of the test target.
#[cfg(test)]
fn erp_file(database: &dyn Database) -> PathBuf {
    let dir = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-in-place-errors");
    let path = dir.join("erp.duckdb");
    let mut file = database
        .connect(&DatabaseLocation::File(path.clone()))
        .unwrap();
    file.execute(&sql!("CREATE TABLE sales (sale_id BIGINT)"), &[])
        .unwrap();
    path
}

/// The PostgreSQL source `erp`, attached as [`ALIAS`], whose resolved connection is
/// `connection`.
#[cfg(test)]
fn postgres(connection: &str) -> InPlacePostgres {
    InPlacePostgres {
        source: "erp".to_owned(),
        postgres: PostgresSource {
            alias: ALIAS.to_owned(),
            connection: connection.to_owned(),
            max_connections: 1,
            query_timeout: Duration::from_secs(1),
        },
        shown: "`erp` (`{ secret = \"erp\" }`)".to_owned(),
    }
}

/// Whether `database` has the DuckDB extension `postgres` cached, or can download it.
/// `false` skips the test, unless `CI` is set: then it fails.
#[cfg(test)]
fn has_postgres(database: &dyn Database) -> bool {
    let ci = RealEnvironment.var("CI").is_some();
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    match session.load_extension(Extension::Postgres) {
        Ok(()) => true,
        Err(PortError::ExtensionUnavailable { .. }) if !ci => false,
        Err(error) => panic!("the DuckDB extension `postgres`: {error}"),
    }
}

/// How the model `sales`, reading `in_place`, fails in a segment of `world`.
#[cfg(test)]
fn failure(world: &World, in_place: InPlace) -> StepFailure {
    let work = SqlWork {
        database: &world.database,
        files: &world.files,
        sql: sql!("SELECT sale_id FROM sales"),
        shaped: None,
        path: None,
        personal: false,
        reads: vec![SqlRead {
            named: std::collections::BTreeMap::new(),
            name: "sales".to_owned(),
            table: "raw.sales".to_owned(),
            columns: Arc::new(Schema::new(vec![Field::new(
                "sale_id",
                DataType::Int64,
                true,
            )])),
        }],
        inputs: Vec::new(),
        catalogs: Vec::new(),
        in_place,
        output: Arc::new(Schema::new(vec![Field::new(
            "sale_id",
            DataType::Int64,
            true,
        )])),
    };
    let inputs = BTreeMap::new();
    let scratch = world::at("scratch");
    world.files.create_dir_all(&scratch).unwrap();
    let output = scratch.join("result.arrow");
    let context = StepContext {
        model: "sales",
        inputs: &inputs,
        output: &output,
        scratch: &scratch,
        cancel: &CancelToken::new(),
        raw_snapshot: None,
        session: None,
    };
    work.run(&context).unwrap_err()
}

#[test]
fn mg_req_0517_in_place_errors_name_the_source() {
    let world = World::new(&[("code/project.toml", "name = \"sales\"\n")]);

    // DuckDB's error about a table the source does not have.
    let path = erp_file(&world.database);
    let in_place = InPlace {
        duckdb_files: vec![InPlaceFile {
            source: "erp".to_owned(),
            alias: ALIAS.to_owned(),
            path,
        }],
        tables: vec![InPlaceTable {
            name: "raw.sales".to_owned(),
            place: vec![ALIAS.to_owned(), "orders".to_owned()],
        }],
        ..InPlace::default()
    };
    let failed = failure(&world, in_place);
    assert!(
        !failed.message.to_string().contains(ALIAS),
        "{}",
        failed.message
    );
    assert!(
        failed.message.to_string().contains("erp"),
        "{}",
        failed.message
    );

    // MG-0410: a connection value that sets a parameter Mergus sets.
    let connection = "postgresql://erp:hunter2@db.internal/erp?application_name=mine";
    let in_place = InPlace {
        postgres: vec![postgres(connection)],
        ..InPlace::default()
    };
    let failed = failure(&world, in_place);
    assert_eq!(failed.code, Some("MG-0410"));
    assert_eq!(
        failed.message,
        "the connection value of source `erp` already sets `application_name`, which Mergus \
         sets for every source session"
    );
}

#[test]
fn a_postgres_source_that_cannot_be_attached_is_mg_0408() {
    let world = World::new(&[("code/project.toml", "name = \"sales\"\n")]);
    // Without the extension, attaching fails before it tries the address.
    if !has_postgres(&world.database) {
        return;
    }
    // Nothing listens on port 1 of the loopback address.
    let connection = "host=127.0.0.1 port=1 dbname=erp user=erp password=hunter2 connect_timeout=1";
    let in_place = InPlace {
        postgres: vec![postgres(connection)],
        ..InPlace::default()
    };
    let failed = failure(&world, in_place);
    assert_eq!(failed.code, Some("MG-0408"), "{}", failed.message);
    assert_eq!(
        failed.message,
        "source `erp` (`{ secret = \"erp\" }`) cannot be attached read-only: the connection failed"
    );
    assert!(
        !failed.message.to_string().contains("hunter2"),
        "{}",
        failed.message
    );
}

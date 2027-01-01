//! What a port answers for a method its implementation does not write: it fails, or says that it
//! has nothing, and never seems to have done the work.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use arrow::datatypes::Schema;
use arrow::record_batch::RecordBatch;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, Extension,
    FileSystem, LoadedExtension, Message, ObjectStore, PortError, PostgresSource, Process,
    ProcessCommand, ProcessOutput, Random, SessionLimit, SqlParser, SqlText, SqlValue, sql,
};

/// Implements only what each port requires.
struct Bare;

impl ObjectStore for Bare {
    fn get(&self, key: &str) -> Result<Vec<u8>, PortError> {
        Err(PortError::Failed(mergus_ports::Message::said(key)))
    }

    fn put(&self, _: &str, _: &[u8]) -> Result<(), PortError> {
        Ok(())
    }

    fn delete(&self, _: &str) -> Result<(), PortError> {
        Ok(())
    }

    fn list(&self, _: &str) -> Result<Vec<String>, PortError> {
        Ok(Vec::new())
    }
}

impl Database for Bare {
    fn connect(&self, _: &DatabaseLocation) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Err(PortError::Failed(Message::said("no connection")))
    }
}

impl FileSystem for Bare {
    fn read(&self, _: &Path) -> Result<Vec<u8>, PortError> {
        Ok(Vec::new())
    }

    fn write(&self, _: &Path, _: &[u8]) -> Result<(), PortError> {
        Ok(())
    }

    fn remove_file(&self, _: &Path) -> Result<(), PortError> {
        Ok(())
    }

    fn create_dir_all(&self, _: &Path) -> Result<(), PortError> {
        Ok(())
    }

    fn list_dir(&self, _: &Path) -> Result<Vec<PathBuf>, PortError> {
        Ok(Vec::new())
    }

    fn exists(&self, _: &Path) -> Result<bool, PortError> {
        Ok(false)
    }
}

impl Process for Bare {
    fn run(&self, _: &ProcessCommand) -> Result<ProcessOutput, PortError> {
        Err(PortError::Failed(Message::said("no program")))
    }
}

impl SqlParser for Bare {
    fn parse(&self, sql: &str) -> Result<String, PortError> {
        Ok(sql.to_owned())
    }
}

/// A connection that keeps what it is asked, each statement with its parameters, and refuses
/// the statements that hold `refused`.
struct Recorder {
    asked: Arc<Mutex<Vec<String>>>,
    refused: &'static str,
}

impl Recorder {
    fn asked(&self, what: String) -> Result<(), PortError> {
        let refused = what.contains(self.refused);
        self.asked
            .lock()
            .map_err(|error| PortError::Failed(Message::said(error)))?
            .push(what);
        if refused {
            return Err(PortError::Failed(Message::said("refused")));
        }
        Ok(())
    }
}

impl DatabaseConnection for Recorder {
    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        let params: Vec<String> = params.iter().map(|value| format!(" [{value:?}]")).collect();
        self.asked(format!("{sql}{}", params.concat())).map(|()| 0)
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        _: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        let empty = || RecordBatch::new_empty(Arc::new(Schema::empty()));
        self.asked(sql.to_string()).map(|()| vec![empty(), empty()])
    }

    fn append_arrow(&mut self, table: &str, _: &RecordBatch) -> Result<(), PortError> {
        self.asked(table.to_owned())
    }

    fn attach_ducklake(
        &mut self,
        catalog: &DuckLakeCatalog,
        _: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        self.asked(catalog.metadata.clone())
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        self.asked(format!("load {extension:?}"))
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        Vec::new()
    }
}

/// What a connection that refuses `refused` is asked by `work`, and whether `work` succeeds.
#[cfg(test)]
fn asked(
    refused: &'static str,
    work: impl FnOnce(&mut Recorder) -> Result<(), PortError>,
) -> (Vec<String>, bool) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let mut connection = Recorder {
        asked: Arc::clone(&asked),
        refused,
    };
    let done = work(&mut connection).is_ok();
    let asked = asked.lock().unwrap().clone();
    (asked, done)
}

/// The text of the failure of `result`.
#[cfg(test)]
fn failure<T>(result: Result<T, PortError>) -> String {
    match result {
        Ok(_) => "it was done".to_owned(),
        Err(error) => crate::said(&error),
    }
}

#[test]
fn mg_req_0248_a_store_that_cannot_write_conditionally_says_so() {
    let error = failure(Bare.put_if("prod/current", b"{}", None));
    assert!(
        error.contains("cannot write `prod/current` conditionally"),
        "{error}"
    );
}

#[test]
fn mg_req_0118_a_file_system_never_seems_to_have_done_what_it_cannot() {
    let (from, to) = (Path::new("/project/a"), Path::new("/project/b"));
    for (done, name) in [
        (Bare.write_new(from, b"x"), "/project/a"),
        (Bare.remove_dir_all(from), "/project/a"),
        (Bare.rename(from, to), "/project/b"),
        (Bare.rename_dir(from, to), "/project/b"),
    ] {
        let said = failure(done);
        assert!(said.contains(name), "{said}");
    }
}

#[test]
fn mg_req_0688_5_a_process_and_a_parser_say_what_they_cannot_do() {
    let unconfined = Process::confinement(&Bare).unwrap_err();
    assert!(matches!(unconfined, PortError::Unconfined(_)));
    assert!(Bare.parse_select_list("a + b").is_err());
}

#[test]
fn mg_req_0454_a_database_without_limits_opens_no_limited_session() {
    let folder = Path::new("landing");
    let error = failure(Bare.connect_files(folder));
    assert!(
        error.contains("cannot limit a connection to `landing`"),
        "{error}"
    );
    let limit = SessionLimit {
        memory: 1,
        threads: NonZeroU32::MIN,
    };
    assert!(Bare.spilling_to(folder).is_none());
    assert!(Bare.limited_to(limit).is_none());
    assert_eq!(Bare.session_limit(), None);
    assert_eq!(Bare.resources().unwrap(), None);
}

/// The PostgreSQL source `crm`.
#[cfg(test)]
fn crm() -> PostgresSource {
    PostgresSource {
        alias: "crm".to_owned(),
        connection: "postgresql://me@db.test/crm".to_owned(),
        max_connections: 3,
        query_timeout: Duration::from_millis(1500),
    }
}

#[test]
fn mg_req_0196_2_a_postgres_source_is_attached_read_only_through_a_secret() {
    let (statements, done) = asked("nothing", |connection| connection.attach_postgres(&crm()));
    assert!(done);
    assert_eq!(statements.len(), 6, "{statements:#?}");
    assert_eq!(statements[0], "load Postgres");
    assert_eq!(
        statements[1..4],
        [
            "SET pg_pool_max_connections = ? [Integer(3)]",
            "SET pg_pool_acquire_mode = ? [Text(\"wait\")]",
            "SET pg_statement_timeout_millis = ? [Integer(1500)]",
        ]
    );
    let create = "CREATE TEMPORARY SECRET \"mergus_source_crm\" (TYPE postgres, URI ?) ";
    assert!(statements[4].starts_with(create), "{}", statements[4]);
    assert!(statements[4].contains("sslmode=verify-full"));
    assert!(statements[4].contains("application_name=mergus"));
    let attach = "ATTACH '' AS \"crm\" (TYPE postgres, SECRET \"mergus_source_crm\", READ_ONLY)";
    assert_eq!(statements[5], attach);
}

#[test]
fn mg_req_0196_2_the_secret_of_a_source_that_is_not_attached_is_dropped() {
    let drop_secret = "DROP TEMPORARY SECRET IF EXISTS \"mergus_source_crm\"";
    let (statements, done) = asked("ATTACH", |connection| connection.attach_postgres(&crm()));
    assert!(!done);
    assert_eq!(statements.last().unwrap(), drop_secret);
    // Detaching drops it too, after the source.
    let (statements, done) = asked("nothing", |connection| connection.detach("crm"));
    assert!(done);
    assert_eq!(statements, ["DETACH \"crm\"", drop_secret]);
}

#[test]
fn mg_req_0604_a_connection_that_cannot_do_a_part_says_so() {
    let mut connection = Recorder {
        asked: Arc::default(),
        refused: "nothing",
    };
    for (error, says) in [
        (failure(connection.connect_again()), "cannot open another"),
        (
            failure(connection.describe(&sql!("SELECT 1"), &[])),
            "cannot describe `SELECT 1`",
        ),
    ] {
        assert!(error.contains(says), "{error}");
    }
    assert!(connection.asked.lock().unwrap().is_empty());
}

#[test]
fn mg_req_0279_a_connection_that_does_not_stream_gives_each_batch_too() {
    let mut given = 0;
    let (_, done) = asked("nothing", |connection| {
        connection.query_arrow_each(&sql!("SELECT 1"), &[], &mut |_| {
            given += 1;
            Ok(())
        })
    });
    assert_eq!((given, done), (2, true));
    let (_, done) = asked("nothing", |connection| {
        connection.query_arrow_each(&sql!("SELECT 1"), &[], &mut |_| {
            Err(PortError::Failed(Message::said("full")))
        })
    });
    assert!(!done);
}

/// Numbers that anyone can guess: whoever has no randomness of the system gives no secret.
struct Guessed;

impl Random for Guessed {
    fn next_u64(&self) -> u64 {
        4
    }

    fn fill(&self, bytes: &mut [u8]) {
        bytes.fill(4);
    }
}

#[test]
fn mg_req_1431_1_a_secret_is_never_guessed() {
    let mut bytes = [0; 4];
    assert!(Guessed.fill_secret(&mut bytes).is_err());
    assert_eq!(bytes, [0; 4]);
}

/// Draws always the same number.
struct Same(u64);

impl Random for Same {
    fn next_u64(&self) -> u64 {
        self.0
    }

    fn fill(&self, _: &mut [u8]) {}
}

/// 1, 2 and 4 minutes, and never more, times a factor from 0.8 to 1.2.
#[test]
fn mg_req_0736_1_the_wait_before_a_retry_doubles() {
    for (attempt, drawn, seconds) in [
        (0, 0, 48),
        (0, 200, 60),
        (0, 400, 72),
        (0, 401, 48),
        (1, 200, 120),
        (2, 200, 240),
        (3, 200, 240),
    ] {
        let wait = mergus_ports::retry_wait(attempt, &Same(drawn));
        assert_eq!(wait, Duration::from_secs(seconds), "{attempt} {drawn}");
    }
}

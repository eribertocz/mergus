//! What a session that runs only SQL of Mergus finds of the ones before it.

use std::fs;
use std::path::Path;

use arrow::array::AsArray;

use super::*;
use crate::Environment as _;
use crate::real::RealEnvironment;
use crate::real::scratch::new_in;

fn database() -> RealDatabase {
    RealDatabase::new(&new_in(std::env::temp_dir(), "mergus-kept"))
}

fn waiting(database: &RealDatabase) -> usize {
    database.kept.waiting()
}

fn number(session: &mut dyn DatabaseConnection, query: &SqlText) -> i64 {
    let batches = session.query_arrow(query, &[]).unwrap();
    arrow::array::cast::as_primitive_array::<arrow::datatypes::Int64Type>(batches[0].column(0))
        .value(0)
}

fn attach(session: &mut dyn DatabaseConnection, file: &Path) {
    let place = [SqlValue::Text(file.display().to_string())];
    session.execute(&sql!("ATTACH ? AS place"), &place).unwrap();
}

#[test]
fn mg_req_0194_a_session_of_mergus_uses_the_instance_of_the_one_before() {
    let database = database();
    let file = new_in(std::env::temp_dir(), "mergus-kept").join("one.duckdb");
    let mut first = database.connect_own().unwrap();
    attach(first.as_mut(), &file);
    for made in [
        sql!("CREATE TABLE place.kept AS SELECT 1 AS id"),
        sql!("CREATE TEMP VIEW seen AS FROM place.kept"),
        sql!("BEGIN"),
        sql!("INSERT INTO place.kept VALUES (2)"),
    ] {
        first.execute(&made, &[]).unwrap();
    }
    drop(first);
    assert_eq!(waiting(&database), 1);
    // The file is closed, and what was not committed is not in it.
    let moved = file.with_extension("moved");
    fs::rename(&file, &moved).unwrap();
    let mut second = database.connect_own().unwrap();
    assert_eq!(waiting(&database), 0);
    assert!(second.execute(&sql!("FROM seen"), &[]).is_err());
    attach(second.as_mut(), &moved);
    let rows = sql!("SELECT count(*) FROM place.kept");
    assert_eq!(number(second.as_mut(), &rows), 1);
    let zone = sql!("SELECT count(*) WHERE current_setting('TimeZone') = 'UTC'");
    assert_eq!(number(second.as_mut(), &zone), 1);
}

#[test]
fn mg_req_0194_two_sessions_at_once_share_nothing() {
    let database = database();
    let mut first = database.connect_own().unwrap();
    let mut second = database.connect_own().unwrap();
    let table = sql!("CREATE TABLE mine AS SELECT 1 AS id");
    first.execute(&table, &[]).unwrap();
    second.execute(&table, &[]).unwrap();
    // What is left in the memory of an instance closes it.
    drop((first, second));
    assert_eq!(waiting(&database), 0);
}

#[test]
fn mg_req_0194_an_instance_waits_only_when_nothing_is_left_in_it() {
    let database = database();
    for left in [
        sql!("CREATE SCHEMA mine"),
        sql!("CREATE VIEW mine AS SELECT 1 AS id"),
        sql!("CREATE MACRO mine() AS 1"),
        sql!("CREATE SEQUENCE mine"),
        sql!("CREATE TYPE mine AS ENUM ('one')"),
        sql!("SET GLOBAL preserve_insertion_order = false"),
        sql!("SELECT 1; set threads = 1"),
        sql!("RESET threads"),
        sql!("PRAGMA enable_progress_bar"),
        sql!("CALL enable_logging()"),
        sql!("CREATE FUNCTION mine() AS 1"),
    ] {
        let mut session = database.connect_own().unwrap();
        session.execute(&left, &[]).unwrap();
        drop(session);
        assert_eq!(waiting(&database), 0, "{}", left.as_str());
    }
    let mut locked = database.connect_own().unwrap();
    locked.lock(&SessionLock::default()).unwrap();
    drop(locked);
    assert_eq!(waiting(&database), 0);
}

#[test]
fn mg_req_0194_an_instance_waits_for_the_last_session_of_its_database() {
    let database = database();
    let mut first = database.connect_own().unwrap();
    attach(first.as_mut(), Path::new(":memory:"));
    let mut again = first.connect_again().unwrap();
    drop(first);
    assert_eq!(waiting(&database), 0);
    let table = sql!("CREATE TABLE place.kept AS SELECT 1 AS id");
    again.execute(&table, &[]).unwrap();
    drop(again);
    assert_eq!(waiting(&database), 1);
}

#[test]
fn mg_req_0716_a_session_of_mergus_has_the_limit_of_its_database() {
    let database = database();
    drop(database.connect_own().unwrap());
    let limit = SessionLimit {
        memory: 100_000_000,
        threads: std::num::NonZeroU32::MIN,
    };
    let limited = database.limited_to(limit).unwrap();
    let mut session = limited.connect_own().unwrap();
    // The instance that waited takes the limit, and keeps it.
    assert_eq!(waiting(&database), 0);
    let one = sql!(
        "SELECT count(*) WHERE current_setting('threads') = 1 \
         AND current_setting('memory_limit') = '95.3 MiB'"
    );
    assert_eq!(number(session.as_mut(), &one), 1);
    drop(session);
    let mut whole = database.connect_own().unwrap();
    assert_eq!(waiting(&database), 1);
    assert_eq!(number(whole.as_mut(), &one), 0);
    drop(whole);
    // Its own one serves it again.
    drop(limited.connect_own().unwrap());
    assert_eq!(waiting(&database), 2);
    let sessions: Vec<_> = (0..6).map(|_| database.connect_own().unwrap()).collect();
    drop(sessions);
    assert_eq!(waiting(&database), 4);
}

#[test]
fn mg_req_1053_2_a_session_of_mergus_spills_where_its_database_says() {
    let database = database();
    drop(database.connect_own().unwrap());
    let folders = ["one", "two"].map(|name| new_in(std::env::temp_dir(), name));
    for (count, folder) in folders.iter().enumerate() {
        let spilling = database.spilling_to(folder).unwrap();
        let mut session = spilling.connect_own().unwrap();
        // The first folder takes the instance that waits, and the second one needs its own.
        assert_eq!(waiting(&database), count);
        let there = SqlValue::Text(folder.display().to_string());
        let said = sql!("SELECT count(*) WHERE current_setting('temp_directory') = ?");
        let batches = session.query_arrow(&said, &[there]).unwrap();
        let said: &arrow::array::Int64Array = batches[0].column(0).as_primitive();
        assert_eq!(said.value(0), 1);
    }
    // Without a folder, none of these two serves.
    drop(database.connect_own().unwrap());
    assert_eq!(waiting(&database), 3);
}

/// What only names the word of such a statement, or changes an attached database, changes nothing.
#[test]
fn mg_req_0194_an_instance_that_is_as_it_was_waits() {
    let database = database();
    let mut session = database.connect_own().unwrap();
    for same in [
        sql!("SELECT current_setting('threads')"),
        sql!("SELECT 1 AS settled; SELECT 2 AS set"),
        sql!("CREATE TEMP TABLE settled AS SELECT 1 AS a"),
        sql!("UPDATE settled SET a = 2"),
    ] {
        session.execute(&same, &[]).unwrap();
    }
    // Nothing is attached, so these fail, and change nothing either.
    for call in [
        sql!("CALL ducklake_flush_inlined_data('store')"),
        sql!("CALL postgres_execute('store', 'SELECT 1')"),
    ] {
        session.execute(&call, &[]).unwrap_err();
    }
    drop(session);
    assert_eq!(waiting(&database), 1);
}

/// A use that failed in the middle of its transaction leaves nothing, and nothing in its file.
#[test]
fn mg_req_0194_a_transaction_that_failed_leaves_nothing() {
    let database = database();
    let file = new_in(std::env::temp_dir(), "mergus-kept").join("one.duckdb");
    let mut first = database.connect_own().unwrap();
    attach(first.as_mut(), &file);
    for made in [
        sql!("CREATE TABLE place.kept (id BIGINT PRIMARY KEY)"),
        sql!("BEGIN"),
        sql!("CREATE TEMP TABLE mine AS SELECT 1 AS id"),
        sql!("INSERT INTO place.kept VALUES (1)"),
    ] {
        first.execute(&made, &[]).unwrap();
    }
    let twice = sql!("INSERT INTO place.kept VALUES (1)");
    first.execute(&twice, &[]).unwrap_err();
    drop(first);
    assert_eq!(waiting(&database), 1);
    let mut second = database.connect_own().unwrap();
    assert!(second.execute(&sql!("FROM mine"), &[]).is_err());
    attach(second.as_mut(), &file);
    let rows = sql!("SELECT count(*) FROM place.kept");
    assert_eq!(number(second.as_mut(), &rows), 0);
}

/// The database of the user, with its extensions; `None` where they cannot be had.
fn with_extensions(extensions: &[Extension]) -> Option<RealDatabase> {
    let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap());
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    for extension in extensions {
        if let Err(error) = session.load_extension(*extension) {
            assert!(RealEnvironment.var("CI").is_none(), "{error}");
            return None;
        }
    }
    Some(database)
}

/// An instance loads each extension once, for every session that it serves.
#[test]
fn mg_req_0194_an_instance_loads_an_extension_once() {
    let Some(database) = with_extensions(&[Extension::Sqlite]) else {
        return;
    };
    let before = database.loads();
    for _ in 0..3 {
        let mut session = database.connect_own().unwrap();
        session.load_extension(Extension::Sqlite).unwrap();
        assert_eq!(session.loaded_extensions().len(), 1);
    }
    assert_eq!(waiting(&database), 1);
    assert_eq!(database.loads(), before + 1);
}

/// The connection of a server stays in no instance: neither its secret nor what its extension was
/// told.
#[test]
fn mg_req_0194_an_instance_with_the_secret_of_a_server_closes() {
    let Some(database) = with_extensions(&[Extension::Postgres]) else {
        return;
    };
    for left in [
        sql!("CREATE TEMPORARY SECRET mine (TYPE postgres, HOST 'db.invalid')"),
        sql!("SET GLOBAL pg_pool_max_connections = 3"),
    ] {
        let mut session = database.connect_own().unwrap();
        session.load_extension(Extension::Postgres).unwrap();
        session.execute(&left, &[]).unwrap();
        drop(session);
        assert_eq!(waiting(&database), 0, "{}", left.as_str());
    }
    let mut session = database.connect_own().unwrap();
    session.load_extension(Extension::Postgres).unwrap();
    drop(session);
    assert_eq!(waiting(&database), 1);
}

/// The key of an encrypted database goes with it: the next session cannot read it without one.
#[test]
fn mg_req_0194_an_instance_forgets_the_key_of_a_database() {
    let Some(database) = with_extensions(&[Extension::Httpfs]) else {
        return;
    };
    let file = new_in(std::env::temp_dir(), "mergus-kept").join("closed.duckdb");
    let place = [SqlValue::Text(file.display().to_string())];
    let mut first = database.connect_own().unwrap();
    first.load_extension(Extension::Httpfs).unwrap();
    let with_key = sql!("ATTACH ? AS place (ENCRYPTION_KEY 'of-the-first')");
    first.execute(&with_key, &place).unwrap();
    let table = sql!("CREATE TABLE place.kept AS SELECT 1 AS id");
    first.execute(&table, &[]).unwrap();
    drop(first);
    assert_eq!(waiting(&database), 1);
    let mut second = database.connect_own().unwrap();
    assert!(second.execute(&sql!("ATTACH ? AS place"), &place).is_err());
}

/// A download that failed is not asked for again, by whichever instance.
#[test]
fn mg_req_0194_one_command_asks_once_for_an_extension() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut database = database();
    database.repository = Some(format!("http://{}", listener.local_addr().unwrap()));
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&asked);
    // Every connection is closed without an answer.
    std::thread::spawn(move || {
        for _ in listener.incoming() {
            counted.fetch_add(1, Ordering::Relaxed);
        }
    });
    let fails = |session: Result<Box<dyn DatabaseConnection>, PortError>| {
        let error = session.unwrap().load_extension(Extension::Sqlite);
        assert_eq!(error.unwrap_err().code(), Some("MG-0104"));
    };
    fails(database.connect_own());
    let once = asked.load(Ordering::Relaxed);
    assert!(once > 0);
    let limit = SessionLimit {
        memory: 100_000_000,
        threads: std::num::NonZeroU32::MIN,
    };
    let limited = database.limited_to(limit).unwrap();
    for database in [&database as &dyn Database, limited.as_ref()] {
        fails(database.connect_own());
        fails(database.connect(&DatabaseLocation::InMemory));
    }
    assert_eq!(asked.load(Ordering::Relaxed), once);
}

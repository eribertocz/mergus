//! What a command that runs on simulated files makes is there for the next look (MG-REQ-0536).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch};
use mergus_ports::real::{RealDatabase, RealEnvironment};
use mergus_ports::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, Disk, DuckLakeAccess,
    DuckLakeCatalog, Environment as _, Extension, FileSystem as _, PortError, SessionLimit,
    SessionLock, SqlValue, sql,
};
use mergus_sim::{CrashingDatabase, SeenDatabase, SimCrash, SimFileSystem, SimOperations};

/// The real engine, with the extensions of the cache of the user.
fn engine() -> RealDatabase {
    RealDatabase::new(&RealEnvironment.cache_dir().unwrap())
}

/// Attaches the SQLite file `place` through `session` with the words `access`.
fn attach(session: &mut dyn DatabaseConnection, place: &Path, is_read_only: bool) {
    let statement = if is_read_only {
        sql!("ATTACH ? AS made (TYPE sqlite, READ_ONLY)")
    } else {
        sql!("ATTACH ? AS made (TYPE sqlite)")
    };
    session.load_extension(Extension::Sqlite).unwrap();
    assert_eq!(session.loaded_extensions().len(), 1);
    let place = SqlValue::Text(place.display().to_string());
    session.execute(&statement, &[place]).unwrap();
}

#[test]
fn mg_req_0536_what_a_command_makes_is_seen_by_the_next_one() {
    let folder = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "sim-seen");
    let (made, read) = (folder.join("made.sqlite"), folder.join("read.sqlite"));
    let real = engine();
    // Its file is really there, and not in the simulated files.
    attach(connected(&real).as_mut(), &read, false);
    let files = SimFileSystem::new();
    {
        let seen = SeenDatabase::new(&real, &files);
        let mut session = connected(&seen);
        attach(session.as_mut(), &made, false);
        assert!(!files.exists(&made).unwrap());
        attach(connected(&seen).as_mut(), &read, true);
        assert!(files.exists(&made).unwrap());
        // A statement with a text that attaches nothing makes no file.
        let other = [SqlValue::Text("/nothing".to_owned())];
        let rows = session.query_arrow(&sql!("SELECT ?"), &other).unwrap();
        assert_eq!(rows.len(), 1);
        session
            .execute(&sql!("CREATE TABLE kept AS SELECT ? AS a"), &other)
            .unwrap();
    }
    assert!(!files.exists(&read).unwrap());
    assert!(!files.exists(Path::new("/nothing")).unwrap());
    // What a command wrote there stays.
    files.write(&made, b"kept").unwrap();
    attach(
        connected(&SeenDatabase::new(&real, &files)).as_mut(),
        &made,
        false,
    );
    assert_eq!(files.read(&made).unwrap(), b"kept");
}

/// A session of `database`.
fn connected(database: &dyn Database) -> Box<dyn DatabaseConnection> {
    database.connect(&DatabaseLocation::InMemory).unwrap()
}

/// MG-REQ-0536 and MG-REQ-0716: with a limit or a folder of its own, the engine is seen too, and
/// what it can use is what it has.
#[test]
fn mg_req_0536_a_limited_engine_is_seen_too() {
    let folder = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "sim-limited");
    let real = engine();
    let files = SimFileSystem::new();
    let resources = real.resources().unwrap();
    assert!(resources.is_some());
    let limit = SessionLimit {
        memory: 256 * 1024 * 1024,
        threads: std::num::NonZeroU32::MIN,
    };
    let places: Vec<PathBuf> = ["one", "two", "three"].map(|name| folder.join(name)).into();
    {
        let seen = SeenDatabase::new(&real, &files);
        assert_eq!(seen.resources().unwrap(), resources);
        assert_eq!(seen.session_limit(), None);
        let limited = seen.limited_to(limit).unwrap();
        assert_eq!(limited.session_limit(), Some(limit));
        assert_eq!(limited.resources().unwrap(), resources);
        let spilling = seen.spilling_to(&folder).unwrap();
        let both = spilling.limited_to(limit).unwrap();
        assert_eq!(both.session_limit(), Some(limit));
        let again = limited.spilling_to(&folder).unwrap();
        assert_eq!(again.session_limit(), Some(limit));
        for (database, place) in [&spilling, &both, &again].into_iter().zip(&places) {
            attach(connected(database.as_ref()).as_mut(), place, false);
        }
    }
    assert!(places.iter().all(|place| files.exists(place).unwrap()));
}

/// Every place of operations is the one file, and rows go through as they are.
#[test]
fn mg_req_0536_the_operations_of_every_place_are_in_one_file() {
    let folder = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "sim-one-file");
    let file = folder.join("operations.sqlite");
    let one = SimOperations::in_file(Box::new(engine()), &file);
    assert_eq!(one.file(), Some(file.as_path()));
    let mut session = connected(&one);
    attach(
        session.as_mut(),
        Path::new("/first/operations.sqlite"),
        false,
    );
    let make = sql!("CREATE TABLE made.runs AS SELECT 7::BIGINT AS id");
    session.execute(&make, &[]).unwrap();
    session
        .execute(&sql!("CREATE TABLE here (id BIGINT)"), &[])
        .unwrap();
    let column: ArrayRef = std::sync::Arc::new(Int64Array::from(vec![8]));
    let batch = RecordBatch::try_from_iter_with_nullable([("id", column, true)]).unwrap();
    session.append_arrow("here", &batch).unwrap();
    drop(session);
    let mut session = connected(&one);
    attach(
        session.as_mut(),
        Path::new("/second/operations.sqlite"),
        true,
    );
    let mut rows = 0;
    let read = sql!("SELECT id FROM made.runs UNION ALL SELECT id FROM made.runs");
    session
        .query_arrow_each(&read, &[], &mut |batch| {
            rows += batch.num_rows();
            Ok(())
        })
        .unwrap();
    assert_eq!(rows, 2);
}

#[test]
fn mg_req_0536_appended_rows_are_in_their_table() {
    let memory = SimOperations::in_memory(Box::new(engine()));
    assert_eq!(memory.file(), None);
    let mut session = connected(&memory);
    session
        .execute(&sql!("CREATE TABLE here (id BIGINT)"), &[])
        .unwrap();
    let column: ArrayRef = std::sync::Arc::new(Int64Array::from(vec![8, 9]));
    let batch = RecordBatch::try_from_iter_with_nullable([("id", column, true)]).unwrap();
    session.append_arrow("here", &batch).unwrap();
    let mut again = session.connect_again().unwrap();
    let rows = again
        .query_arrow(&sql!("SELECT id FROM here"), &[])
        .unwrap();
    assert_eq!(rows[0].num_rows(), 2);
}

/// A store in SQLite that a command makes is seen; one that it only reads is not made.
#[test]
fn mg_req_0532_a_store_that_a_command_makes_is_seen() {
    let folder = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "sim-store");
    let file = folder.join("catalog.sqlite");
    let catalog = DuckLakeCatalog {
        alias: "store".to_owned(),
        metadata: format!("sqlite:{}", file.display()),
        data_path: format!("{}/", folder.join("data").display()),
        encrypted: false,
        writer: None,
    };
    let real = engine();
    for read_only in [false, true] {
        let files = SimFileSystem::new();
        let access = DuckLakeAccess {
            read_only,
            snapshot: None,
        };
        {
            let seen = SeenDatabase::new(&real, &files);
            connected(&seen).attach_ducklake(&catalog, &access).unwrap();
        }
        assert_eq!(files.exists(&file).unwrap(), !read_only);
    }
}

/// MG-REQ-0528 and MG-REQ-0543.4: the disk that a test gives a folder holds what is in it.
#[test]
fn mg_req_0528_a_simulated_folder_has_the_disk_it_is_given() {
    let files = SimFileSystem::new();
    let disk = |kind: &str| Disk {
        network: Some(kind.to_owned()),
        encrypted: None,
        ..Disk::default()
    };
    files.set_disk(Path::new("/share"), disk("nfs4"));
    files.set_disk(Path::new("/share/inner"), disk("cifs"));
    assert_eq!(files.disk(Path::new("/share/data/a")), disk("nfs4"));
    assert_eq!(files.disk(Path::new("/share/inner/a")), disk("cifs"));
    assert_eq!(files.disk(Path::new("/work")), Disk::default());
}

/// What the engine says of a query is what is told, seen or not.
#[test]
fn mg_req_0536_what_the_engine_says_goes_through_as_it_is() {
    let real = engine();
    let files = SimFileSystem::new();
    let seen = SeenDatabase::new(&real, &files);
    let limit = SessionLimit {
        memory: 256 * 1024 * 1024,
        threads: std::num::NonZeroU32::MIN,
    };
    let limited = seen.limited_to(limit).unwrap();
    let query = sql!("SELECT 7::BIGINT AS id");
    for database in [&seen as &dyn Database, limited.as_ref()] {
        let columns = connected(database).describe(&query, &[]).unwrap();
        assert_eq!(columns.len(), 1);
        assert_eq!(columns[0].name, "id");
    }
    // A session that is locked is locked in the engine.
    let mut locked = connected(&seen);
    locked.lock(&SessionLock::default()).unwrap();
    let set = sql!("SET threads = 1");
    let refused = locked.execute(&set, &[]).unwrap_err();
    assert!(
        matches!(refused, PortError::LockRefused { .. }),
        "{refused:?}"
    );
}

/// MG-REQ-0128: attaching the store is a step at which the process can die, and it is done when
/// the process lives.
#[test]
fn mg_req_0128_attaching_the_store_is_a_step() {
    let folder = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "sim-attached");
    let store = DuckLakeCatalog {
        alias: "store".to_owned(),
        metadata: format!("sqlite:{}", folder.join("catalog.sqlite").display()),
        data_path: format!("{}/", folder.join("data").display()).replace('\\', "/"),
        encrypted: false,
        writer: None,
    };
    let attached = |crash: SimCrash| {
        let database = CrashingDatabase::new(Arc::new(engine()), Arc::new(crash));
        let mut session = connected(&database);
        session.attach_ducklake(&store, &DuckLakeAccess::default())?;
        session.execute(&sql!("CREATE TABLE store.main.made (id BIGINT)"), &[])
    };
    assert!(attached(SimCrash::at(1)).is_err());
    attached(SimCrash::never()).unwrap();
}

/// What the engine is told goes through too: when to stop, and what a session may use.
#[test]
fn mg_req_0536_what_the_engine_is_told_goes_through_as_it_is() {
    let limit = SessionLimit {
        memory: 256 * 1024 * 1024,
        threads: std::num::NonZeroU32::MIN,
    };
    let limited = engine().limited_to(limit).unwrap();
    let files = SimFileSystem::new();
    let seen = SeenDatabase::new(limited.as_ref(), &files);
    assert_eq!(seen.session_limit(), Some(limit));
    let mut session = connected(&seen);
    let cancel = CancelToken::new();
    session.interrupt_on(&cancel);
    let query = sql!("SELECT 1");
    session.query_arrow(&query, &[]).unwrap();
    cancel.cancel();
    let stopped = session.query_arrow(&query, &[]).unwrap_err();
    assert_eq!(stopped, PortError::Cancelled);
}

/// What is made at once is seen while its session is still open.
#[test]
fn mg_req_0536_what_a_command_makes_at_once_is_seen_before_it_ends() {
    let folder = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "sim-at-once");
    let made = folder.join("made.sqlite");
    let real = engine();
    let files = SimFileSystem::new();
    let seen = SeenDatabase::at_once(&real, &files);
    let mut session = connected(&seen);
    attach(session.as_mut(), &made, false);
    assert!(files.exists(&made).unwrap());
}

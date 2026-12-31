// size: one kind of failure per port, each with the case that causes it
//! MG-REQ-0153: a port failure carries its kind, set where the cause is known, and each kind
//! has its code.

use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::Duration;

use arrow::error::ArrowError;
use mergus_ports::real::{
    RealDatabase, RealEnvironment, RealFileSystem, RealNetwork, RealPython, RealPythonInstaller,
};
use mergus_ports::{
    Cause, Database, DatabaseLocation, Environment, FileSystem, HttpRequest, Message, Network,
    Operation, Place, PortError, PortName, PythonInstaller,
};

/// A new, empty directory for the test `name`, under the target directory of the tests.
#[cfg(test)]
fn scratch(name: &str) -> PathBuf {
    crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), &format!("failures-{name}"))
}

#[cfg(test)]
fn place() -> Place {
    Place::new(PortName::FileSystem, Operation::Read, "/data/orders.arrow")
}

/// Checks that `error` has `code` and that its message holds each of `named`.
#[cfg(test)]
#[track_caller]
fn check(error: &PortError, code: &str, named: &[&str]) {
    assert_eq!(error.code(), Some(code), "{error:?}");
    let message = crate::said(error);
    for part in named {
        assert!(message.contains(part), "`{part}` is not in: {message}");
    }
}

#[test]
fn mg_req_0153_port_failures_are_typed() {
    let kinds = [
        (ErrorKind::ConnectionRefused, "MG-0104"),
        (ErrorKind::ConnectionReset, "MG-0104"),
        (ErrorKind::ConnectionAborted, "MG-0104"),
        (ErrorKind::HostUnreachable, "MG-0104"),
        (ErrorKind::NetworkUnreachable, "MG-0104"),
        (ErrorKind::NetworkDown, "MG-0104"),
        (ErrorKind::StaleNetworkFileHandle, "MG-0104"),
        (ErrorKind::TimedOut, "MG-0105"),
        (ErrorKind::StorageFull, "MG-0106"),
        (ErrorKind::QuotaExceeded, "MG-0106"),
        (ErrorKind::PermissionDenied, "MG-0107"),
        (ErrorKind::ReadOnlyFilesystem, "MG-0107"),
        (ErrorKind::NotFound, "MG-0108"),
        (ErrorKind::InvalidData, "MG-0109"),
    ];
    for (kind, code) in kinds {
        let error = place().io(&Error::from(kind));
        // MG-REQ-0153.4: the port, the operation and the path.
        let named = ["the file system cannot read", "/data/orders.arrow"];
        check(&error, code, &named);
        assert_eq!(error.kind_code(), Some(code));
    }
}

#[test]
fn mg_req_0153_1_extension_hosts_and_interpreters_have_their_kind() {
    let extension = PortError::ExtensionUnavailable {
        extension: "ducklake".to_owned(),
        host: "extensions.duckdb.org".to_owned(),
        cache_dir: PathBuf::from("/cache"),
    };
    check(&extension, "MG-0104", &["extensions.duckdb.org", "/cache"]);
    let missing = scratch("interpreter").join("no-python");
    let shown = missing.display().to_string();
    let located = RealPython::locate(Some(&missing), Path::new(""), Vec::new()).unwrap_err();
    check(&located, "MG-0108", &[&shown]);
    let opened = RealPythonInstaller
        .open(&missing, Vec::new())
        .err()
        .unwrap();
    check(&opened, "MG-0108", &[&shown]);
}

#[test]
fn mg_req_0153_1_the_kind_is_never_guessed_from_a_text() {
    let texts = [
        "No space left on device",
        "Permission denied",
        "Connection refused",
        "No such file or directory",
        "timed out",
    ];
    for text in texts {
        let error = place().io(&Error::other(text));
        assert_eq!(error, place().failed(text));
        assert_eq!(error.code(), None);
        assert_eq!(PortError::Failed(Message::said(text)).code(), None);
    }
}

#[test]
fn mg_req_0153_2_a_failure_with_a_code_of_its_own_is_of_no_kind() {
    let own = [
        (
            PortError::Unconfined(Message::said("no namespaces")),
            "MG-0649",
        ),
        (
            PortError::SessionParameterSet {
                source_name: "erp".to_owned(),
                parameter: "options".to_owned(),
            },
            "MG-0410",
        ),
    ];
    for (error, code) in own {
        assert_eq!(error.code(), Some(code));
        assert_eq!(error.kind_code(), None);
    }
}

#[test]
fn mg_req_0153_3_a_cancellation_and_other_failures_have_no_kind() {
    let others = [
        PortError::Cancelled,
        PortError::Conflict("a".to_owned()),
        PortError::Refused {
            said: "Parser Error: x".to_owned(),
            line: None,
        },
        place().failed("it is a directory"),
    ];
    for error in others {
        assert_eq!((error.code(), error.kind_code()), (None, None), "{error}");
    }
}

#[test]
fn mg_req_0153_arrow_files_are_decoded_or_fail_with_their_kind() {
    let full = || Error::from(ErrorKind::StorageFull);
    let damaged = ArrowError::ParseError("no footer".to_owned());
    check(
        &place().decoding(&damaged),
        "MG-0109",
        &["/data/orders.arrow", "no footer"],
    );
    // A file shorter than its footer ends early, or is sought before its start.
    for kind in [ErrorKind::UnexpectedEof, ErrorKind::InvalidInput] {
        let cut = ArrowError::IoError("cut".to_owned(), Error::from(kind));
        check(&place().decoding(&cut), "MG-0109", &["/data/orders.arrow"]);
    }
    let written = ArrowError::IoError("full".to_owned(), full());
    check(&place().encoding(&written), "MG-0106", &[]);
    check(&place().decoding(&written), "MG-0106", &[]);
    assert_eq!(place().encoding(&damaged).code(), None);
}

#[test]
fn mg_req_0153_real_file_system_names_the_operation_and_the_path() {
    let missing = scratch("files").join("missing.csv");
    let shown = missing.display().to_string();
    let files = RealFileSystem;
    let named = |operation: &str| format!("the file system cannot {operation}");
    check(
        &files.read(&missing).unwrap_err(),
        "MG-0108",
        &[&named("read"), &shown],
    );
    check(
        &files.open(&missing).err().unwrap(),
        "MG-0108",
        &[&named("open"), &shown],
    );
    check(
        &files.list_dir(&missing).unwrap_err(),
        "MG-0108",
        &[&named("list"), &shown],
    );
    check(
        &files.remove_file(&missing).unwrap_err(),
        "MG-0108",
        &[&named("remove"), &shown],
    );
    check(
        &files.rename(&missing, &missing).unwrap_err(),
        "MG-0108",
        &[&named("rename"), &shown],
    );
    let failures = [
        ("flush", files.sync_file(&missing).unwrap_err()),
        ("resolve", files.canonicalize(&missing).unwrap_err()),
        ("describe", files.entry(&missing).unwrap_err()),
        ("lock", files.lock_existing(&missing).unwrap_err()),
    ];
    for (operation, failure) in failures {
        check(&failure, "MG-0108", &[&named(operation), &shown]);
    }
}

#[test]
fn mg_req_0153_real_file_system_creates_directories_or_says_why() {
    let dir = scratch("directories");
    let private = dir.join("private");
    RealFileSystem.create_private_dir(&private).unwrap();
    assert!(RealFileSystem.exists(&private).unwrap());
    let file = dir.join("file");
    RealFileSystem.write(&file, b"x").unwrap();
    let below = file.join("below");
    let error = RealFileSystem.create_dir_all(&below).unwrap_err();
    let shown = below.display().to_string();
    assert!(crate::said(&error).contains(&shown), "{error}");
}

/// A root that does not exist is not entered: the directory of the process stays.
#[test]
fn mg_req_0153_a_root_that_cannot_be_entered_is_missing() {
    let environment = RealEnvironment;
    let before = environment.current_dir().unwrap();
    assert!(before.is_absolute());
    let missing = scratch("root").join("missing");
    let error = RealDatabase::resolve_from(&missing).unwrap_err();
    let shown = missing.display().to_string();
    check(&error, "MG-0108", &["the database cannot enter", &shown]);
    assert_eq!(environment.current_dir().unwrap(), before);
}

/// A file system with only what the trait requires: the rest is the trait's default.
struct Required;

impl FileSystem for Required {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        RealFileSystem.read(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        RealFileSystem.write(path, contents)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        RealFileSystem.remove_file(path)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        RealFileSystem.create_dir_all(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        RealFileSystem.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        RealFileSystem.exists(path)
    }
}

#[test]
fn mg_req_0153_the_default_lock_needs_an_existing_file() {
    let path = scratch("default-lock").join("run.lock");
    let error = Required.lock_existing(&path).err().unwrap();
    let shown = path.display().to_string();
    check(&error, "MG-0108", &["the file system cannot lock", &shown]);
    Required.write(&path, b"").unwrap();
    assert!(Required.lock_existing(&path).unwrap().is_some());
}

/// `/dev/full` answers every write with "no space left on device".
#[cfg(target_os = "linux")]
#[test]
fn mg_req_0153_real_file_system_reports_a_full_disk() {
    let error = RealFileSystem
        .write(Path::new("/dev/full"), b"x")
        .unwrap_err();
    check(
        &error,
        "MG-0106",
        &["the file system cannot write", "/dev/full"],
    );
}

/// The system refuses to run a file that is not executable, whoever runs it.
#[cfg(unix)]
#[test]
fn mg_req_0153_real_process_reports_access_denied() {
    use mergus_ports::real::RealProcess;
    use mergus_ports::{Process, ProcessCommand};

    let program = scratch("process").join("program");
    RealFileSystem.write(&program, b"#!/bin/sh\n").unwrap();
    let shown = program.display().to_string();
    let command = ProcessCommand {
        program: shown.clone(),
        args: vec!["hunter2".to_owned()],
        ..ProcessCommand::default()
    };
    let error = RealProcess.run(&command).unwrap_err();
    check(
        &error,
        "MG-0107",
        &["the operating system cannot run", &shown],
    );
    assert!(!crate::said(&error).contains("hunter2"), "{error}");
}

/// Nothing listens on port 1 of this machine. Neither the path nor the query of the URL,
/// which can hold a secret, is shown (MG-REQ-1002).
#[test]
fn mg_req_0153_real_network_reports_an_unreachable_host() {
    let network = RealNetwork::new();
    let connected = network.tcp_connect("127.0.0.1", 1).err().unwrap();
    check(
        &connected,
        "MG-0104",
        &["the network cannot connect to", "127.0.0.1:1"],
    );
    let request = HttpRequest {
        method: "GET".to_owned(),
        url: "http://127.0.0.1:1/hooks/hunter2?token=hunter3".to_owned(),
        headers: Vec::new(),
        body: Vec::new(),
    };
    let sent = network
        .http_within(&request, Duration::from_secs(30))
        .unwrap_err();
    check(
        &sent,
        "MG-0104",
        &["the network cannot send a request to", "127.0.0.1"],
    );
    assert!(!format!("{sent:?} {sent}").contains("hunter"), "{sent}");
}

#[test]
fn mg_req_0153_real_database_names_the_file_it_cannot_open() {
    let dir = scratch("database");
    let database = RealDatabase::new(&dir);
    let failure = |location: DatabaseLocation| database.connect(&location).err().unwrap();
    let text = dir.join("text.duckdb");
    RealFileSystem.write(&text, &[b'x'; 16 * 1024]).unwrap();
    let shown = text.display().to_string();
    for location in [
        DatabaseLocation::File(text.clone()),
        DatabaseLocation::ReadOnly(text),
    ] {
        check(
            &failure(location),
            "MG-0109",
            &["the database cannot open", &shown],
        );
    }
    let missing = dir.join("no").join("file.duckdb");
    let shown = missing.display().to_string();
    for location in [
        DatabaseLocation::File(missing.clone()),
        DatabaseLocation::ReadOnly(missing),
    ] {
        check(
            &failure(location),
            "MG-0108",
            &["the database cannot open", &shown],
        );
    }
}

#[test]
fn mg_req_0153_4_a_timeout_names_the_limit_and_the_program() {
    let error = PortError::TimedOut {
        place: Place::new(PortName::Python, Operation::Run, "/venv/bin/python"),
        after: Some(Duration::from_secs(60)),
    };
    check(
        &error,
        "MG-0105",
        &["/venv/bin/python", "60s", "the Python runner cannot run"],
    );
    let cause = Cause {
        place: Place::new(
            PortName::Network,
            Operation::SendRequestTo,
            "hooks.example.com",
        ),
        detail: None,
    };
    assert_eq!(
        crate::said(&PortError::Unreachable(cause)),
        "`hooks.example.com` cannot be reached: the network cannot send a request to it"
    );
}

/// The real `append` and the trait's default keep the first bytes only, create a missing file
/// only when they keep none, and refuse a file shorter than what they keep.
#[test]
fn mg_req_1355_an_append_keeps_the_first_bytes_only() {
    let dir = scratch("append");
    let both: [&dyn FileSystem; 2] = [&RealFileSystem, &Required];
    for (index, files) in both.into_iter().enumerate() {
        let path = dir.join(format!("{index}.jsonl"));
        let missing = files.append(&path, 1, b"x").unwrap_err();
        assert!(matches!(missing, PortError::NotFound(_)), "{missing}");
        assert!(!files.exists(&path).unwrap());
        files.append(&path, 0, b"one\ntw").unwrap();
        files.append(&path, 4, b"2\n").unwrap();
        assert_eq!(files.read(&path).unwrap(), b"one\n2\n");
        files.append(&path, 6, b"3\n").unwrap();
        assert_eq!(files.read(&path).unwrap(), b"one\n2\n3\n");
        let short = files.append(&path, 9, b"x").unwrap_err();
        assert!(matches!(short, PortError::Failed(_)), "{short}");
        assert_eq!(files.read(&path).unwrap(), b"one\n2\n3\n");
    }
}

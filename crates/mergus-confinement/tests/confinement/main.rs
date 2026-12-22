//! MG-REQ-0688: what a confined child can and cannot do, on the system the test runs on. The
//! child is this test program, copied to a directory of its own and started again to run
//! [`probe`]: it needs no interpreter, and is the same on every system. No test needs an
//! administrator.

#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "MG-REQ-0688: the tests start real processes and try real files and connections"
)]

mod child;
mod probe;

use std::io::Read;
use std::net::{TcpListener, UdpSocket};
use std::path::Path;
use std::time::Duration;

use mergus_confinement::{Command, ConfinementError, check, spawn};

use child::{outcome, setting, start};

#[test]
fn mg_req_0688_the_mechanism_of_this_system_is_there() {
    check().unwrap();
}

#[test]
fn mg_req_0688_what_the_child_needs_works() {
    let setting = setting("allowed");
    for (name, target) in [
        ("write", setting.dir.join("new.txt")),
        ("list", setting.dir.clone()),
        ("read", setting.given.join("data.txt")),
    ] {
        assert_eq!(outcome(&setting, name, &shown(&target)), "ok", "{name}");
    }
    assert_eq!(outcome(&setting, "thread", ""), "ok");
}

#[test]
fn mg_req_0688_no_file_outside_is_read_or_written() {
    let setting = setting("files");
    let outside = setting.outside.join("secret.txt");
    let given = setting.given.join("data.txt");
    for (name, target) in [
        ("read", outside.clone()),
        ("list", setting.outside.clone()),
        ("write", setting.outside.join("new.txt")),
        ("write", outside.clone()),
        ("write", given.clone()),
        ("cut", outside.clone()),
        ("cut", given.clone()),
        ("remove", outside.clone()),
        ("remove", given.clone()),
        ("read-only", outside.clone()),
        ("read-only", given.clone()),
    ] {
        let seen = outcome(&setting, name, &shown(&target));
        assert_eq!(seen, "PermissionDenied", "{name} {}", target.display());
    }
    // Linux answers that a link crosses two file systems.
    assert_ne!(outcome(&setting, "link", &shown(&outside)), "ok");
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "secret");
    assert_eq!(std::fs::read_to_string(&given).unwrap(), "data");
    assert!(
        !std::fs::metadata(&outside)
            .unwrap()
            .permissions()
            .readonly()
    );
    assert!(!setting.outside.join("new.txt").exists());
}

#[test]
fn mg_req_0688_the_home_of_the_user_is_not_listed() {
    let setting = setting("home");
    let home = std::env::home_dir().unwrap();
    assert_eq!(outcome(&setting, "list", &shown(&home)), "PermissionDenied");
}

#[test]
fn mg_req_0688_no_connection_is_opened() {
    let setting = setting("network");
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let port = server.local_addr().unwrap().port();
    // An address of the documentation range: nothing answers there, and no packet may leave.
    for (name, target) in [
        ("connect", format!("127.0.0.1:{port}")),
        ("connect", "192.0.2.1:443".to_owned()),
    ] {
        let seen = outcome(&setting, name, &target);
        assert_ne!(seen, "ok", "{name} {target}");
    }
    let accepted = server.accept();
    assert!(accepted.is_err(), "a connection arrived: {accepted:?}");
}

#[test]
fn mg_req_0688_no_datagram_arrives() {
    let setting = setting("datagram");
    let server = UdpSocket::bind("127.0.0.1:0").unwrap();
    let wait = Duration::from_secs(2);
    server.set_read_timeout(Some(wait)).unwrap();
    let address = server.local_addr().unwrap();
    // The server does hear a program that is not confined.
    let free = UdpSocket::bind("127.0.0.1:0").unwrap();
    free.send_to(b"free", address).unwrap();
    let mut heard = [0; 8];
    assert_eq!(server.recv(&mut heard).unwrap(), 4);

    let seen = outcome(&setting, "datagram", &address.to_string());
    let arrived = server.recv(&mut heard);
    assert!(arrived.is_err(), "a datagram arrived: {arrived:?}, {seen}");
    // Windows drops the datagram and does not tell the program that sent it.
    if !cfg!(windows) {
        assert_ne!(seen, "ok");
    }
}

#[test]
fn mg_req_0688_no_process_is_started() {
    let setting = setting("process");
    let own = shown(&setting.program);
    let system = if cfg!(windows) {
        format!(
            "{}\\System32\\whoami.exe",
            std::env::var("SYSTEMROOT").unwrap()
        )
    } else {
        "/bin/sh".to_owned()
    };
    for program in [own, system] {
        let seen = outcome(&setting, "start", &program);
        assert_ne!(seen, "ok", "{program}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn mg_req_0688_no_other_process_is_read() {
    // The environment of Mergus holds the secrets; `/proc` shows it to programs of the user.
    let setting = setting("proc");
    let own = "/proc/self/environ";
    assert_eq!(outcome(&setting, "read", own), "ok");
    let ours = format!("/proc/{}/environ", std::process::id());
    assert_eq!(outcome(&setting, "read", &ours), "PermissionDenied");
}

#[test]
fn mg_req_0688_the_environment_is_the_one_given() {
    let setting = setting("environment");
    let seen = outcome(&setting, "environment", "");
    assert!(seen.contains("MERGUS_PROBE="), "{seen}");
    assert!(!seen.contains("CARGO"), "{seen}");
}

#[test]
fn mg_req_0688_a_child_is_stopped() {
    let setting = setting("stop");
    let mut child = start(&setting, "wait", "");
    let mut pipes = child.take_pipes().unwrap();
    assert!(child.take_pipes().is_none());
    assert_eq!(child.try_wait().unwrap(), None);
    child.kill().unwrap();
    assert!(child.try_wait().unwrap().is_some());
    child.kill().unwrap();
    let mut rest = Vec::new();
    pipes.stdout.read_to_end(&mut rest).unwrap();
}

#[test]
fn mg_req_0688_a_missing_program_is_an_error() {
    let setting = setting("missing");
    let command = Command {
        program: setting.given.join("nothing"),
        ..setting.command("read", "")
    };
    let error = spawn(&command).unwrap_err();
    // `sandbox-exec` starts, and says itself that the program does not.
    assert!(matches!(error, ConfinementError::Start { .. }), "{error:?}");
}

/// `path` as an argument.
fn shown(path: &Path) -> String {
    path.display().to_string()
}

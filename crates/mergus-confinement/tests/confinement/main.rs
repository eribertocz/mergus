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
mod process;

use std::io::Read;
use std::net::{TcpListener, UdpSocket};
use std::path::Path;
use std::time::Duration;

#[cfg(target_os = "linux")]
use mergus_confinement::ReadPath;
use mergus_confinement::{Command, ConfinementError, check, spawn};

#[cfg(target_os = "linux")]
use child::seen_by;
use child::{MARK, Setting, once_free, outcome, setting, start};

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
    // The server does hear the same probe when nothing confines it.
    let free = unconfined(&setting, "datagram", &address.to_string());
    let mut heard = [0; 8];
    assert_eq!(server.recv(&mut heard).unwrap(), 5, "{free:?}");

    let seen = outcome(&setting, "datagram", &address.to_string());
    let arrived = server.recv(&mut heard);
    assert!(arrived.is_err(), "a datagram arrived: {arrived:?}, {seen}");
    // Windows drops a filtered datagram after `send_to` returned, so its answer says nothing.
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
fn mg_req_0688_no_attribute_of_an_open_file_is_changed() {
    let setting = setting("attribute");
    let given = shown(&setting.given.join("data.txt"));
    assert_eq!(outcome(&setting, "attribute", &given), "PermissionDenied");
}

#[cfg(target_os = "linux")]
#[test]
fn mg_req_0688_no_other_process_is_read() {
    // The environment of Mergus holds the secrets; `/proc` shows it to programs of the user.
    let setting = setting("proc");
    let own = "/proc/self/environ";
    assert_eq!(outcome(&setting, "read", own), "ok");
    assert_eq!(outcome(&setting, "list", "/proc/self"), "ok");
    let ours = format!("/proc/{}/environ", std::process::id());
    assert_eq!(outcome(&setting, "read", &ours), "PermissionDenied");
}

/// The calls of a probe that did not answer as `expected`, among what it `seen`.
#[cfg(test)]
fn others<'a>(seen: &'a str, expected: &str) -> Vec<&'a str> {
    let calls: Vec<&str> = seen.split(' ').collect();
    assert!(calls.iter().all(|call| call.contains(':')), "{seen}");
    let differs = |call: &&str| {
        call.split_once(':')
            .is_none_or(|(_, seen)| seen != expected)
    };
    calls.into_iter().filter(differs).collect()
}

/// MG-REQ-0688.9: a process outside keeps its limits, its priority and its processors, and gets
/// no signal; the child changes its own, but for what the system refuses to every confined child.
#[test]
fn mg_req_0688_9_only_the_child_itself_is_changed() {
    let setting = setting("change");
    let outside = std::process::id().to_string();
    // The same calls do reach this process when nothing confines them.
    let free = unconfined(&setting, "change", &outside);
    let free = String::from_utf8(free.stdout).unwrap();
    let free = free.lines().find_map(|line| line.split_once(MARK)).unwrap();
    assert_eq!(others(free.1, "ok"), Vec::<&str>::new());

    let seen = outcome(&setting, "change", &outside);
    assert_eq!(others(&seen, "PermissionDenied"), Vec::<&str>::new());
    let own = outcome(&setting, "change", "0");
    // On Linux before Landlock 6 no signal is sent at all. The sandbox of macOS lets no process
    // change a priority, its own included.
    let refused = others(&own, "ok");
    let known = |call: &&str| {
        (cfg!(target_os = "linux") && *call == "signal:PermissionDenied")
            || (cfg!(target_os = "macos") && *call == "priority:PermissionDenied")
    };
    assert!(refused.iter().all(known), "{own}");
}

#[cfg(target_os = "linux")]
#[test]
fn mg_req_0688_9_no_group_is_changed_and_no_directory_is_watched() {
    let setting = setting("reach");
    let seen = outcome(&setting, "reach", &std::process::id().to_string());
    assert_eq!(others(&seen, "PermissionDenied"), Vec::<&str>::new());
}

/// A descriptor of a store stays readable whatever the rules say.
#[cfg(target_os = "linux")]
#[test]
#[allow(
    unsafe_code,
    reason = "MG-REQ-0170: the standard library opens no descriptor that a child inherits"
)]
fn mg_req_0688_no_open_file_of_mergus_reaches_the_child() {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let setting = setting("descriptor");
    let secret = std::fs::File::open(setting.outside.join("secret.txt")).unwrap();
    // SAFETY: the descriptor is open. The child gives no file of its own a number from 500.
    let copy = unsafe { libc::fcntl(secret.as_raw_fd(), libc::F_DUPFD, 500) };
    // SAFETY: the new descriptor is owned here only.
    let shared = unsafe { OwnedFd::from_raw_fd(copy) };
    let seen = outcome(&setting, "descriptor", &shared.as_raw_fd().to_string());
    assert_eq!(seen, "NotFound");
}

/// The child has its three pipes, and the list it opens to count them.
#[cfg(target_os = "linux")]
#[test]
fn mg_req_0688_the_child_starts_with_its_pipes_only() {
    let setting = setting("descriptors");
    assert_eq!(outcome(&setting, "descriptors", ""), "4");
}

/// A file given by its own path is one the child reads and does not write.
#[cfg(target_os = "linux")]
#[test]
fn mg_req_0688_a_file_given_to_read_is_not_written() {
    let setting = setting("file");
    let file = setting.outside.join("secret.txt");
    for (name, expected) in [("read", "ok"), ("write", "PermissionDenied")] {
        let mut command = setting.command(name, &shown(&file));
        command.read.push(ReadPath {
            path: file.clone(),
            owned: true,
        });
        assert_eq!(seen_by(&command), expected, "{name}");
    }
}

#[test]
fn mg_req_0688_the_environment_is_the_one_given() {
    let setting = setting("environment");
    let seen = outcome(&setting, "environment", "");
    assert!(seen.contains("MERGUS_PROBE="), "{seen}");
    assert!(!seen.contains("CARGO"), "{seen}");
}

/// Windows gives the child the folder of its AppContainer for its own data and its temporary
/// files, whatever its environment says, and the folder ends with the child (MG-REQ-0688.8).
#[cfg(windows)]
#[test]
fn mg_req_0688_the_folder_of_the_container_ends_with_the_child() {
    let setting = setting("places");
    let seen = outcome(&setting, "places", "");
    let packages = Path::new(&std::env::var("LOCALAPPDATA").unwrap()).join("Packages");
    let places: Vec<&Path> = seen.split('|').map(Path::new).collect();
    assert_eq!(places.len(), 3, "{seen}");
    let start = format!("mergus.child.{}.", std::process::id());
    for place in places {
        let inside = place.strip_prefix(&packages);
        let own = inside.ok().and_then(|inside| inside.iter().next());
        let own = own.unwrap_or_else(|| panic!("outside {}: {seen}", packages.display()));
        assert!(own.to_string_lossy().starts_with(&start), "{seen}");
        assert!(!packages.join(own).exists(), "{seen}");
    }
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

/// What the probe `name` on `target` prints when nothing confines it.
#[cfg(test)]
fn unconfined(setting: &Setting, name: &str, target: &str) -> std::process::Output {
    let probe = setting.command(name, target);
    let mut command = std::process::Command::new(&probe.program);
    command.args(&probe.args).envs(probe.env);
    once_free(|| command.output(), |error| Some(error.kind()))
}

/// `path` as an argument.
fn shown(path: &Path) -> String {
    path.display().to_string()
}

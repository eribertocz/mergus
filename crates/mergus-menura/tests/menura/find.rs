//! MG-REQ-0221: which Menura a command runs, and how Mergus downloads its own copy.

#![cfg(test)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mergus_contracts::hash::sha256_hex;
use mergus_contracts::names::{MENURA_ARCHIVES, MENURA_VERSION};
use mergus_menura::{Archive, Finder, Found, MenuraError, Origin};
use mergus_ports::{
    EntryKind, FileSystem, HttpResponse, ProcessOutput, Timestamp, passed_variables,
};
use mergus_sim::{
    ClockFaults, FileSystemFaults, NetworkFaults, Rate, SimClock, SimEnvironment, SimFileSystem,
    SimNetwork, SimProcess,
};

use super::pinned::migration_report;

/// The name of the archive the tests download.
const FILE: &str = "menura-1.7.0-test.tar.gz";

/// The host of the releases, and the one that serves their files.
const RELEASE: &str = "https://github.com/eribertocz/menura/releases/download/v1.7.0/";
const SERVED: &str = "https://files.test/menura";

/// The program in the archive.
const PROGRAM: &[u8] = b"the program menura";

/// The absolute path of `parts` under the root of this system.
fn at(parts: &[&str]) -> PathBuf {
    let root = if cfg!(windows) { "C:\\" } else { "/" };
    parts
        .iter()
        .fold(PathBuf::from(root), |path, part| path.join(part))
}

/// The name of the program on this system.
fn name() -> String {
    format!("menura{}", std::env::consts::EXE_SUFFIX)
}

/// The archive of a release: the program and a licence at its root.
fn archive() -> Vec<u8> {
    let packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(packed);
    for (name, contents) in [("LICENSE", &b"text"[..]), (&name(), PROGRAM)] {
        let mut header = tar::Header::new_gnu();
        header.set_size(contents.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, name, contents).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

/// A machine whose programs, variables and network a test sets.
struct Machine {
    process: SimProcess,
    files: SimFileSystem,
    network: SimNetwork,
    vars: Vec<(String, String)>,
    sha256: String,
    may_download: bool,
}

impl Machine {
    /// One without Menura, on which the release can be downloaded.
    fn new() -> Self {
        let start = Timestamp::from_unix_nanos(0);
        let clock = Arc::new(SimClock::new(1, start, ClockFaults::default()));
        let network = SimNetwork::new(1, NetworkFaults::default(), clock);
        let served = |status, location: &str, body| HttpResponse {
            status,
            headers: vec![("Location".to_owned(), location.to_owned())],
            body,
        };
        network.route(&format!("{RELEASE}{FILE}"), served(302, SERVED, Vec::new()));
        network.route(SERVED, served(200, "", archive()));
        let machine = Self {
            process: SimProcess::new(),
            files: SimFileSystem::new(),
            network,
            vars: Vec::new(),
            sha256: sha256_hex(&archive()),
            may_download: true,
        };
        machine.files.create_dir_all(&at(&["shop"])).unwrap();
        machine.answers(&own(&name()), MENURA_VERSION);
        machine
    }

    /// Sets the variable `name`.
    fn var(mut self, name: &str, value: &str) -> Self {
        self.vars.push((name.to_owned(), value.to_owned()));
        self
    }

    /// Sets `PATH` to `folders`.
    fn path(self, folders: &[PathBuf]) -> Self {
        let path = std::env::join_paths(folders).unwrap();
        self.var("PATH", path.to_str().unwrap())
    }

    /// Makes the program `file` say it is Menura `version`.
    fn answers(&self, file: &Path, version: &str) {
        let output = ProcessOutput {
            code: Some(0),
            stdout: migration_report(version).to_string().into_bytes(),
            stderr: Vec::new(),
        };
        self.process.register(&file.display().to_string(), output);
    }

    /// Puts Menura `version` in `folder`.
    fn holds(&self, folder: &Path, version: &str) {
        self.files.create_dir_all(folder).unwrap();
        let file = folder.join(name());
        self.files.write(&file, b"another").unwrap();
        self.answers(&file, version);
    }

    /// What the project `shop` finds.
    fn find(&self) -> Result<Found, MenuraError> {
        let environment = SimEnvironment::new(self.vars.clone(), None);
        let archive = Archive {
            file: FILE,
            sha256: &self.sha256,
        };
        let found = Finder {
            process: &self.process,
            environment: &environment,
            files: &self.files,
            network: &self.network,
            project: &at(&["shop"]),
            cache: Some(&at(&["cache"])),
            archive: Some(archive),
            may_download: self.may_download,
        }
        .find(&at(&["shop", "ossie", "shop.yaml"]));
        // MG-REQ-1067: a program is started with the allowlist, and nothing else.
        for run in self.process.runs() {
            assert!(run.clear_env);
            assert_eq!(run.env, passed_variables(&environment));
        }
        found
    }
}

/// The file `file` of Mergus's own copy.
fn own(file: &str) -> PathBuf {
    at(&["cache", "menura", MENURA_VERSION, file])
}

/// The program and the origin of `found`.
fn used(found: &Found) -> (PathBuf, Origin) {
    (PathBuf::from(&found.program), found.origin)
}

#[test]
fn mg_req_0221_menura_found_or_fetched_verified() {
    // .3: without a program, the archive of the release is downloaded, once.
    let machine = Machine::new();
    let found = machine.find().unwrap();
    assert_eq!(used(&found), (own(&name()), Origin::Own));
    assert_eq!(found.version, MENURA_VERSION);
    assert_eq!(machine.files.read(&own(&name())).unwrap(), PROGRAM);
    machine.network.route(SERVED, gone());
    // The copy is left as it is while it is the program of the archive: a running one cannot be
    // replaced on Windows. A link to the same bytes stays a link.
    let same = at(&["same"]);
    machine.files.write(&same, PROGRAM).unwrap();
    machine.files.remove_file(&own(&name())).unwrap();
    machine.files.symlink(&same, &own(&name())).unwrap();
    assert_eq!(machine.find().unwrap(), found);
    let entry = machine.files.entry(&own(&name())).unwrap();
    assert_eq!(entry.kind, EntryKind::SymbolicLink);
    // What is beside the archive is always the program in it: a project cannot plant another.
    machine.files.write(&own(&name()), b"planted").unwrap();
    assert_eq!(machine.find().unwrap(), found);
    assert_eq!(machine.files.read(&own(&name())).unwrap(), PROGRAM);

    // .2: a program on `PATH` comes before it.
    let bin = at(&["bin"]);
    let machine = Machine::new().path(std::slice::from_ref(&bin));
    machine.holds(&bin, "1.10.2");
    let found = machine.find().unwrap();
    assert_eq!(used(&found), (bin.join(name()), Origin::Path));
    assert_eq!(found.version, "1.10.2");

    // .1: the variable comes before `PATH`, and nothing else is tried.
    let given = at(&["opt", "menura"]);
    let machine = machine.var("MERGUS_MENURA", given.to_str().unwrap());
    let error = machine.find().unwrap_err();
    assert_eq!(error.code(), "MG-0206", "{error}");
    machine.answers(&given, "1.7.4");
    assert_eq!(
        used(&machine.find().unwrap()),
        (given.clone(), Origin::Variable)
    );
    machine.answers(&given, "2.0.0");
    let error = machine.find().unwrap_err();
    assert_eq!(error.code(), "MG-0206", "{error}");
    assert!(error.to_string().contains("2.0.0"), "{error}");
}

/// The answer of a host without the file.
fn gone() -> HttpResponse {
    HttpResponse {
        status: 404,
        headers: Vec::new(),
        body: Vec::new(),
    }
}

/// MG-REQ-0221.1: a path that is not absolute depends on the folder Mergus runs in.
#[test]
fn mg_req_0221_1_a_relative_path_is_refused() {
    let machine = Machine::new().var("MERGUS_MENURA", "bin/menura");
    machine.answers(Path::new("bin/menura"), MENURA_VERSION);
    let error = machine.find().unwrap_err();
    assert_eq!(error.code(), "MG-0206", "{error}");
    assert!(machine.process.runs().is_empty());
}

/// MG-REQ-0221.2: no program of the project, nor one in a relative folder, is ever run, and a
/// version Mergus does not accept is named.
#[test]
fn mg_req_0221_2_only_accepted_programs_outside_the_project() {
    let inside = at(&["shop", "bin"]);
    let (linked, old) = (at(&["linked"]), at(&["old"]));
    let folders = [
        PathBuf::from("bin"),
        PathBuf::new(),
        inside.clone(),
        linked.clone(),
        old.clone(),
    ];
    let machine = Machine::new().path(&folders);
    machine.holds(&inside, MENURA_VERSION);
    machine.files.symlink(&inside, &linked).unwrap();
    machine.answers(&linked.join(name()), MENURA_VERSION);
    machine.holds(Path::new("bin"), MENURA_VERSION);
    machine.holds(&old, "1.3.0");
    let found = machine.find().unwrap();
    assert_eq!(found.origin, Origin::Own);
    assert_eq!(found.notices.len(), 1, "{found:?}");
    assert!(found.notices[0].to_string().contains("1.3.0"), "{found:?}");
    let runs = machine.process.runs();
    let ran: Vec<&str> = runs.iter().map(|run| run.program.as_str()).collect();
    let own = own(&name());
    assert_eq!(
        ran,
        [old.join(name()).to_str().unwrap(), own.to_str().unwrap()]
    );
}

/// MG-REQ-0221.3: an archive that is not the one of the release, changed or cut, is an error and
/// leaves nothing; nor is one in the cache used.
#[test]
fn mg_req_0221_3_another_archive_is_refused() {
    let mut changed = archive();
    changed[20] ^= 1;
    let cut = archive()[..archive().len() / 2].to_vec();
    for body in [changed.clone(), cut, Vec::new()] {
        let machine = Machine::new();
        let response = HttpResponse {
            status: 200,
            headers: Vec::new(),
            body,
        };
        machine.network.route(SERVED, response);
        let error = machine.find().unwrap_err();
        assert_eq!(error.code(), "MG-0216", "{error}");
        assert!(!machine.files.exists(&own(FILE)).unwrap());
        assert!(!machine.files.exists(&own(&name())).unwrap());
        assert!(machine.process.runs().is_empty());
    }
    let machine = Machine::new();
    machine.find().unwrap();
    machine.files.write(&own(FILE), &changed).unwrap();
    let error = machine.find().unwrap_err();
    assert_eq!(error.code(), "MG-0216", "{error}");
    assert!(!machine.files.exists(&own(FILE)).unwrap());
    // The next command downloads it again.
    assert_eq!(machine.find().unwrap().origin, Origin::Own);
}

/// MG-REQ-0221.4, .5: without a program and without a download, the error says why Menura is
/// needed, what could not be reached and how to go on, and never asks for Rust.
#[test]
fn mg_req_0221_5_no_program_says_how_to_go_on() {
    let unreachable = Machine::new();
    unreachable.network.route(SERVED, gone());
    let forbidden = Machine::new().var("MERGUS_NO_DOWNLOAD", "1");
    let mut reading = Machine::new();
    reading.may_download = false;
    for (machine, cause) in [
        (&unreachable, "files.test"),
        (&forbidden, "MERGUS_NO_DOWNLOAD=1"),
        (&reading, "none is on this machine yet"),
    ] {
        let error = machine.find().unwrap_err();
        assert_eq!(error.code(), "MG-0215", "{error}");
        let text = error.to_string();
        assert!(!text.contains(": ;"), "{text}");
        for said in [
            cause,
            "the project has metrics",
            "MERGUS_MENURA",
            "connect this machine",
        ] {
            assert!(text.contains(said), "{said}: {text}");
        }
        for never in ["cargo", "Rust"] {
            assert!(!text.contains(never), "{text}");
        }
        assert!(!machine.files.exists(&at(&["cache"])).unwrap());
    }
    // The programs on `PATH` that were not used are named, before the cause.
    let old = at(&["old"]);
    let refused = Machine::new()
        .var("MERGUS_NO_DOWNLOAD", "1")
        .path(std::slice::from_ref(&old));
    refused.holds(&old, "1.3.0");
    let text = refused.find().unwrap_err().to_string();
    let (program, cause) = (text.find("1.3.0"), text.find("none is on this machine"));
    assert!(program.is_some() && program < cause, "{text}");
    // A copy that is there needs no network.
    let found = Machine::new();
    found.find().unwrap();
    let forbidden = found.var("MERGUS_NO_DOWNLOAD", "1");
    assert_eq!(forbidden.find().unwrap().origin, Origin::Own);
}

/// MG-REQ-0221.3: commands that start at once leave one whole copy.
#[test]
fn mg_req_0221_3_commands_at_once_leave_one_copy() {
    let machine = Machine::new();
    let found: Vec<Found> = std::thread::scope(|scope| {
        let commands: Vec<_> = (0..8).map(|_| scope.spawn(|| machine.find())).collect();
        let ended = commands.into_iter().map(|command| command.join().unwrap());
        ended.collect::<Result<_, _>>().unwrap()
    });
    assert!(found.iter().all(|each| *each == found[0]), "{found:?}");
    assert_eq!(machine.files.read(&own(&name())).unwrap(), PROGRAM);
    assert_eq!(machine.files.read(&own(FILE)).unwrap(), archive());
    let folder = at(&["cache", "menura", MENURA_VERSION]);
    assert_eq!(machine.files.list_dir(&folder).unwrap().len(), 2);
}

/// MG-REQ-0221.6: `mergus doctor` says where the program comes from.
#[test]
fn mg_req_0221_6_each_origin_is_told() {
    let told = [Origin::Variable, Origin::Path, Origin::Own].map(Origin::describe);
    for (told, said) in told.iter().zip(["MERGUS_MENURA", "PATH", "downloaded"]) {
        assert!(told.to_string().contains(said), "{told}");
    }
}

/// MG-REQ-0221.3: the archive is the one of this system and this processor.
#[test]
fn mg_req_0221_3_the_archive_is_the_one_of_this_platform() {
    let (system, processor) = (std::env::consts::OS, std::env::consts::ARCH);
    let mut archives = MENURA_ARCHIVES.iter();
    let expected = archives.find(|it| it.0 == system && it.1 == processor);
    let found = Archive::of_this_platform();
    assert_eq!(found.map(|it| it.file), expected.map(|it| it.2));
    assert_eq!(found.map(|it| it.sha256), expected.map(|it| it.3));
}

/// MG-REQ-0221.3: a cache that cannot hold the copy is named, and no program is run.
#[test]
fn mg_req_0221_3_a_cache_that_cannot_hold_the_copy_is_named() {
    let mut machine = Machine::new();
    let full = FileSystemFaults {
        full_disk: Rate::ALWAYS,
    };
    machine.files = SimFileSystem::with_faults(1, full);
    let error = machine.find().unwrap_err();
    assert_eq!(error.code(), "MG-0217", "{error}");
    assert!(error.to_string().contains(MENURA_VERSION), "{error}");
    assert!(machine.process.runs().is_empty());
}

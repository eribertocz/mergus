//! MG-REQ-1354, MG-REQ-1550, MG-REQ-1551: what an installer runs, with the real binary on
//! real files: the version, a project named by its file, the places a run writes in, and the
//! check of a stopped copy of them. The parts that need the DuckDB extensions skip when they
//! are not cached and cannot be downloaded and `CI` is unset; in CI they fail instead.

#![cfg(test)]

use std::path::{Path, PathBuf};

use mergus_ports::real::{RealEnvironment, RealFileSystem};
use mergus_ports::{EntryKind, Environment, FileSystem};
use serde_json::Value;

use crate::new_rows_run::can_publish;
use crate::state::{Ran, at, mergus, mergus_with, scratch, snapshot, write};
use crate::support::has_extensions;

/// The project of a copy: every location is outside it but gold's.
const COPIED: &str = "name = \"demo\"\n\n[gold]\nprofile = \"local\"\nlocation = \"gold\"\n\n\
                      [raw]\nprofile = \"local\"\nlocation = \"../demo-raw\"\n\n\
                      [ops]\nprofile = \"local\"\nlocation = \"../demo-ops\"\n";

/// The variables that move the temporary directory to `temporary` and the home and cache of
/// the user to `home`, on every system.
fn moved(temporary: &Path, home: &Path) -> Vec<(String, String)> {
    [
        ("TMPDIR", temporary),
        ("TMP", temporary),
        ("TEMP", temporary),
        ("XDG_CACHE_HOME", home),
        ("HOME", home),
        ("LOCALAPPDATA", home),
    ]
    .map(|(name, path)| (name.to_owned(), path.display().to_string()))
    .to_vec()
}

/// The names in the directory `path`, sorted.
fn names(path: &Path) -> Vec<String> {
    let mut names: Vec<String> = RealFileSystem
        .list_dir(path)
        .unwrap()
        .iter()
        .map(|entry| entry.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Copies the directory `from` to `to`.
fn copy(from: &Path, to: &Path) {
    RealFileSystem.create_dir_all(to).unwrap();
    for entry in RealFileSystem.list_dir(from).unwrap() {
        let target = to.join(entry.file_name().unwrap());
        if RealFileSystem.entry(&entry).unwrap().kind == EntryKind::Directory {
            copy(&entry, &target);
        } else {
            write(&target, &RealFileSystem.read(&entry).unwrap());
        }
    }
}

/// Each error code of the standard error of `ran`, in order.
fn codes(ran: &Ran) -> Vec<&str> {
    ran.stderr
        .lines()
        .filter_map(|line| line.strip_prefix("error[")?.split(']').next())
        .collect()
}

#[test]
fn mg_req_1354_installer_commands() {
    let base = scratch("installer");
    // MG-REQ-1354.1: the version and a line feed, with no project.
    let ran = mergus(&base, &["--version"]);
    let version = format!("mergus {}\n", env!("CARGO_PKG_VERSION"));
    assert_eq!((ran.code, ran.stdout), (Some(0), version));
    assert_eq!(ran.stderr, "");
    assert_eq!(names(&base), [""; 0]);

    // MG-REQ-1354.2: the project is the directory of the file, from any directory, absolute
    // or relative; the project above the current directory is not taken.
    let (project, elsewhere) = (base.join("project"), at(&base, "other/below"));
    write(&project.join("project.toml"), b"name = \"sales\"\n");
    write(&at(&base, "other/project.toml"), b"nmae = \"other\"\n");
    RealFileSystem.create_dir_all(&elsewhere).unwrap();
    let file = project.join("project.toml").display().to_string();
    for given in [file.as_str(), "../../project/project.toml"] {
        let ran = mergus(&elsewhere, &["validate", "--project-file", given]);
        assert_eq!(ran.code, Some(0), "{given}: {}", ran.stderr);
    }
    write(&project.join("sales.toml"), b"name = \"sales\"\n");
    for given in [
        "../../project/sales.toml",
        "../../none/project.toml",
        "../../project",
    ] {
        let ran = mergus(&elsewhere, &["validate", "--project-file", given]);
        assert_eq!(
            (ran.code, codes(&ran)),
            (Some(1), vec!["MG-1320"]),
            "{given}"
        );
        assert!(ran.stderr.contains(given), "{}", ran.stderr);
    }
    validate_reads_secret_files(&base, &project, &elsewhere);
}

/// MG-REQ-1354.3: `validate` reads each secret file, shows none of it and writes nothing.
fn validate_reads_secret_files(base: &Path, project: &Path, elsewhere: &Path) {
    let file = project.join("project.toml").display().to_string();
    let source = "kind = \"database\"\nengine = \"postgresql\"\n\
                  connection = { file = \"../crm\" }\n";
    write(&at(project, "sources/crm.toml"), source.as_bytes());
    let validate = ["validate", "--project-file", &file];
    for (content, code) in [(None, 1), (Some("\n"), 1), (Some("hunter2\n"), 0)] {
        if let Some(content) = content {
            write(&base.join("crm"), content.as_bytes());
        }
        let before = snapshot(base, &[]);
        let ran = mergus(elsewhere, &validate);
        assert_eq!(ran.code, Some(code), "{content:?}: {}", ran.stderr);
        assert_eq!(ran.stderr.contains("MG-1018"), code == 1, "{}", ran.stderr);
        assert!(!format!("{}{}", ran.stdout, ran.stderr).contains("hunter2"));
        assert_eq!(snapshot(base, &[]), before);
        assert!(names(base).iter().all(|name| name != "sales-raw"));
    }
}

/// Checks the zones the demo wrote in `path`, and gives it a cache outside the project in place
/// of its gold zone: without one the run needs no Menura.
fn move_the_cache(path: &Path) {
    let written = String::from_utf8(RealFileSystem.read(path).unwrap()).unwrap();
    for zone in ["raw", "ops"] {
        let expected = format!("[{zone}]\nprofile = \"local\"\nlocation = \"../demo-{zone}\"\n");
        assert!(written.contains(&expected), "{written}");
    }
    let gold = "[gold]\nprofile = \"local\"\nlocation = \"gold\"\n";
    assert!(written.contains(gold), "{written}");
    let written = written.replace(gold, "[cache]\nlocation = \"../cache\"\n");
    write(path, written.as_bytes());
}

#[test]
fn mg_req_1550_writes_only_in_declared_places() {
    if !has_extensions() {
        return;
    }
    let base = scratch("places");
    let (project, elsewhere) = (base.join("demo"), at(&base, "other/below"));
    let (temporary, home) = (base.join("temporary"), base.join("home"));
    for directory in [&project, &elsewhere, &temporary, &home] {
        RealFileSystem.create_dir_all(directory).unwrap();
    }
    let ran = mergus(&project, &["init", "--demo", "--yes"]);
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
    let path = project.join("project.toml");
    move_the_cache(&path);
    // The extensions the tests already have, so that the run downloads none.
    let cached = RealEnvironment.cache_dir().unwrap().join("mergus");
    copy(&cached.join("duckdb"), &at(&base, "cache/duckdb"));

    let file = path.display().to_string();
    let env = moved(&temporary, &home);
    let ran = mergus_with(&elsewhere, &["run", "--project-file", &file], env.clone());
    assert_eq!(ran.code, Some(0), "{}{}", ran.stdout, ran.stderr);
    let places = [
        "cache",
        "demo",
        "demo-ops",
        "demo-raw",
        "home",
        "other",
        "temporary",
    ];
    assert_eq!(names(&base), places);
    for empty in [&elsewhere, &temporary, &home] {
        assert_eq!(names(empty), [""; 0], "{}", empty.display());
    }
    assert!(names(&base.join("demo-raw")).contains(&"catalog.ducklake".to_owned()));
    assert!(names(&base.join("demo-ops")).contains(&"catalog.ducklake".to_owned()));

    // Emptying the cache loses nothing: the project is still valid and its state readable.
    RealFileSystem.remove_dir_all(&base.join("cache")).unwrap();
    let ran = mergus_with(&elsewhere, &["validate", "--project-file", &file], env);
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
}

/// A stopped copy of the state one publication of the demo leaves, one directory per place.
fn stopped_copy(name: &str) -> PathBuf {
    let base = scratch(name);
    let project = base.join("demo");
    RealFileSystem.create_dir_all(&project).unwrap();
    for args in [&["init", "--demo", "--yes"][..], &["run"]] {
        let ran = mergus(&project, args);
        assert_eq!(ran.code, Some(0), "{args:?}: {}{}", ran.stdout, ran.stderr);
    }
    let copy = base.join("copy");
    RealFileSystem.create_dir_all(&copy).unwrap();
    for (place, directory) in [
        ("gold", "demo/gold"),
        ("raw", "demo-raw"),
        ("ops", "demo-ops"),
        ("project", "demo"),
    ] {
        RealFileSystem
            .rename_dir(&at(&base, directory), &copy.join(place))
            .unwrap();
    }
    write(&at(&copy, "project/project.toml"), COPIED.as_bytes());
    copy
}

/// Runs `backup verify` on `copy`, from the directory that holds it, and checks that it
/// changed nothing and left the temporary directory empty.
fn verify(copy: &Path, args: &[&str]) -> Ran {
    let base = copy.parent().unwrap();
    let temporary = scratch("verify-temporary");
    let mut env = moved(&temporary, base);
    env.truncate(3);
    let before = snapshot(base, &[]);
    let mut all = vec!["backup", "verify", "copy"];
    all.extend(args);
    let ran = mergus_with(base, &all, env);
    assert_eq!(snapshot(base, &[]), before, "{all:?}");
    assert_eq!(names(&temporary), [""; 0]);
    ran
}

#[test]
fn mg_req_1551_backup_verify_checks_a_stopped_copy() {
    if !can_publish() {
        return;
    }
    let copy = stopped_copy("verify");
    // A source whose secret the copy does not hold: it is left unresolved (MG-REQ-1551.3).
    write(
        &at(&copy, "project/sources/crm.toml"),
        b"kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"crm\" }\n",
    );
    let ran = verify(&copy, &[]);
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
    assert_eq!(ran.stderr, "");
    let ran = verify(&copy, &["--json"]);
    assert_eq!((ran.code, ran.stderr.as_str()), (Some(0), ""));
    assert_eq!(kinds(&ran), ["run_started", "run_finished"]);

    missing_places(&copy);
    broken_copy(&copy);
}

/// The types of the events of `ran`.
fn kinds(ran: &Ran) -> Vec<String> {
    let kind = |line: &str| {
        let event: Value = serde_json::from_str(line).unwrap();
        event["type"].as_str().unwrap().to_owned()
    };
    ran.stdout.lines().map(kind).collect()
}

/// MG-REQ-1551.1 and MG-REQ-1551.6: only the places the copied `project.toml` sets are
/// needed, and a key that names a path the copy cannot hold is a missing place.
fn missing_places(copy: &Path) {
    let raw = copy.join("raw");
    let aside = copy.parent().unwrap().join("aside");
    RealFileSystem.rename_dir(&raw, &aside).unwrap();
    let ran = verify(copy, &[]);
    assert_eq!((ran.code, codes(&ran)), (Some(1), vec!["MG-1502"]));
    assert!(ran.stderr.contains("the place `raw`"), "{}", ran.stderr);

    let project = at(copy, "project/project.toml");
    let without = COPIED.replace(
        "[raw]\nprofile = \"local\"\nlocation = \"../demo-raw\"\n\n",
        "",
    );
    write(&project, without.as_bytes());
    let ran = verify(copy, &[]);
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
    RealFileSystem.rename_dir(&aside, &raw).unwrap();

    let outside = COPIED.replace(
        "location = \"../demo-raw\"\n",
        "location = \"../demo-raw\"\ncatalog = \"../demo-raw.ducklake\"\n",
    );
    write(&project, outside.as_bytes());
    let ran = verify(copy, &[]);
    assert_eq!((ran.code, codes(&ran)), (Some(1), vec!["MG-1502"]));
    assert!(ran.stderr.contains("`raw.catalog`"), "{}", ran.stderr);
    write(&project, COPIED.as_bytes());

    let none = scratch("verify-none");
    RealFileSystem.create_dir_all(&none.join("copy")).unwrap();
    let ran = verify(&none.join("copy"), &[]);
    assert_eq!((ran.code, codes(&ran)), (Some(1), vec!["MG-1502"]));
    assert!(ran.stderr.contains("the place `project`"), "{}", ran.stderr);
}

/// MG-REQ-1551.3 and MG-REQ-1551.7: every finding comes in one pass, with the highest exit
/// code, and an extension that is not in the cache is not downloaded.
fn broken_copy(copy: &Path) {
    // An empty cache: the pinned table cannot be read, and nothing is written in it.
    let project = at(copy, "project/project.toml");
    let cached = format!("{COPIED}\n[cache]\nlocation = \"../../empty\"\n");
    write(&project, cached.as_bytes());
    let ran = verify(copy, &[]);
    assert_eq!((ran.code, codes(&ran)), (Some(1), vec!["MG-1503"]));
    assert!(
        ran.stderr.contains("`ducklake` is not in the cache"),
        "{}",
        ran.stderr
    );

    several_findings(copy);
}

/// A key stage 1 refuses, a newer state, a broken audit log and a lost data file, in one copy.
fn several_findings(copy: &Path) {
    let project = at(copy, "project/project.toml");
    write(&project, format!("nmae = \"x\"\n{COPIED}").as_bytes());
    write(
        &at(copy, "project/.mergus/state_version"),
        br#"{"state_version":3}"#,
    );
    write(
        &at(copy, "gold/catalog/state_version"),
        br#"{"state_version":3}"#,
    );
    let log = at(copy, "ops/audit.jsonl");
    let audit = String::from_utf8(RealFileSystem.read(&log).unwrap()).unwrap();
    write(
        &log,
        audit.replace("\"sequence\":1", "\"sequence\":2").as_bytes(),
    );
    for table in RealFileSystem
        .list_dir(&at(copy, "gold/data/main"))
        .unwrap()
    {
        RealFileSystem.remove_dir_all(&table).unwrap();
    }
    let ran = verify(copy, &[]);
    assert_eq!(ran.code, Some(6), "{}", ran.stderr);
    let expected = ["MG-0304", "MG-1015", "MG-1501", "MG-1501", "MG-1503"];
    assert_eq!(codes(&ran), expected, "{}", ran.stderr);
    let manifests = at(copy, "gold/catalog/manifests");
    let manifest = &RealFileSystem.list_dir(&manifests).unwrap()[0];
    let pinned = manifest.file_stem().unwrap().to_string_lossy();
    assert!(ran.stderr.contains(&*pinned), "{}", ran.stderr);
    assert!(ran.stderr.contains("`gold.sales.orders`"), "{}", ran.stderr);
    let ran = verify(copy, &["--json"]);
    assert_eq!(ran.code, Some(6));
    let mut stream = vec!["run_started"];
    stream.extend(expected.map(|_| "diagnostic"));
    stream.push("run_finished");
    assert_eq!(kinds(&ran), stream);

    // A manifest changed after it was published breaks its chain.
    let text = String::from_utf8(RealFileSystem.read(manifest).unwrap()).unwrap();
    let changed = text.replace("\"row_count\":1000", "\"row_count\":1001");
    assert_ne!(changed, text);
    write(manifest, changed.as_bytes());
    let ran = verify(copy, &[]);
    assert!(codes(&ran).contains(&"MG-1016"), "{}", ran.stderr);
}

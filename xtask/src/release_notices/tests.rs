//! Tests of the notices and of the SBOM licenses, on the crates of
//! `xtask/fixtures/release_notices/` (MG-REQ-1631).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use super::{Crate, check_sboms, crates, libraries, linked, notices, run, sbom};
use crate::json::Json;
use crate::workspace;

/// A list that `ui/scripts/libraries.ts` writes.
const LIBRARIES: &str = r#"[{"name": "lit", "version": "3.3.3", "license": "BSD-3-Clause",
    "text": "BSD 3-Clause License\n\nCopyright (c) 2017 Google LLC."}]"#;

const APACHE: &str = "The Apache text of the repository.\n";

fn fixture(name: &str) -> PathBuf {
    let root = workspace::root().unwrap();
    root.join("xtask/fixtures/release_notices").join(name)
}

fn key(name: &str, version: &str) -> (String, String) {
    (name.to_owned(), version.to_owned())
}

fn krate(license: &str, dir: &str) -> Crate {
    Crate {
        license: license.to_owned(),
        authors: vec!["Someone".to_owned()],
        dir: fixture(dir),
    }
}

/// Runs [`notices`] on the crate `name` 1.0.0 with the given license and directory.
fn notices_of(license: &str, dir: &str) -> Result<String, String> {
    let linked = BTreeSet::from([key("one", "1.0.0")]);
    let crates = BTreeMap::from([(key("one", "1.0.0"), krate(license, dir))]);
    notices("Mergus\n", &linked, &crates, APACHE).map_err(|failure| format!("{failure:?}"))
}

#[test]
fn mg_req_1631_linked_crates_are_the_third_party_ones() {
    let tree = "mergus-cli v0.9.0 (/src/crates/mergus-cli)\nb v1.0.0\na v2.0.0+x\n\
                b v1.0.0 (*)\nmergus-plan v0.9.0 (/src/crates/mergus-plan) (*)\n";
    let expected = BTreeSet::from([key("a", "2.0.0+x"), key("b", "1.0.0")]);
    assert_eq!(linked(tree).ok(), Some(expected));
    assert!(linked("mergus-cli v0.9.0 (/src)\n").is_err());
    assert!(linked("no version\n").is_err());
}

#[test]
fn mg_req_1631_crates_are_read_from_the_metadata() {
    let metadata = r#"{"packages": [{"name": "a", "version": "1.0.0", "authors": ["Someone"],
        "license": "MIT/Apache-2.0", "manifest_path": "/registry/a-1.0.0/Cargo.toml"}]}"#;
    let found = crates(&Json::parse(metadata).unwrap());
    let found = found.get(&key("a", "1.0.0")).unwrap();
    assert_eq!(found.license, "MIT OR Apache-2.0");
    assert_eq!(found.authors, ["Someone"]);
    assert_eq!(found.dir, PathBuf::from("/registry/a-1.0.0"));
}

#[test]
fn mg_req_1631_notices_start_with_the_repository_notice_and_sort_the_crates() {
    let keys = [key("b", "1.0.0"), key("a", "2.0.0"), key("a", "1.0.0")];
    let linked = BTreeSet::from(keys.clone());
    let crates = keys.map(|key| (key, krate("MIT", "both")));
    let text = notices("Mergus\n", &linked, &BTreeMap::from(crates), APACHE).unwrap();
    assert!(text.starts_with("Mergus\n"));
    let at = |entry: &str| text.find(entry).unwrap();
    assert!(at("\na 1.0.0\n") < at("\na 2.0.0\n"));
    assert!(at("\na 2.0.0\n") < at("\nb 1.0.0\n"));
}

#[test]
fn mg_req_1631_an_entry_holds_the_license_the_copyright_and_every_text() {
    let text = notices_of("MIT OR Apache-2.0", "both").unwrap();
    assert!(text.contains("one 1.0.0\nLicense: MIT OR Apache-2.0\n"));
    assert!(text.contains("\nCopyright (c) 2024 The Both Authors\n---"));
    assert!(text.contains("Permission is hereby granted"));
    assert!(text.contains("TERMS AND CONDITIONS FOR USE"));
    assert!(!text.contains(APACHE));
}

#[test]
fn mg_req_1631_a_missing_text_is_the_standard_one() {
    let text = notices_of("Zlib OR Apache-2.0 OR MIT", "bare").unwrap();
    assert!(text.contains("The package states no copyright line.\nAuthors: Someone\n"));
    assert!(text.contains(APACHE));
    assert!(text.contains("Permission is hereby granted, free of charge"));
    assert!(text.contains("Altered source versions must be plainly marked"));
}

#[test]
fn mg_req_1631_a_license_without_a_text_fails() {
    for (license, problem) in [
        ("", "names no license"),
        ("Unicode-3.0", "has no text of `Unicode-3.0`"),
        ("CC0-1.0", "has no text of `CC0-1.0`"),
        ("Unheard-1.0", "`Unheard-1.0` is not a known license"),
    ] {
        let failure = notices_of(license, "bare").unwrap_err();
        assert!(failure.contains(problem), "{failure}");
    }
}

#[test]
fn mg_req_1631_an_sbom_component_without_an_spdx_license_fails() {
    let path = fixture("sbom.json");
    let sbom = Json::parse(&workspace::read(&path).unwrap()).unwrap();
    let suffix = "no SPDX `expression` or `license.id` (MG-REQ-1631.2)";
    assert_eq!(
        sbom::findings(&sbom),
        [
            format!("nested 0.9.0: {suffix}"),
            format!("named 1.0.0: {suffix}"),
            format!("empty 1.0.0: {suffix}"),
        ]
    );
    assert!(check_sboms(&[path.to_string_lossy().into_owned()]).is_err());
    assert!(check_sboms(&[]).is_err());
}

#[test]
fn mg_req_1631_the_release_workflow_writes_and_checks_the_notices() {
    let root = workspace::root().unwrap();
    let workflow = workspace::read(&root.join(".github/workflows/release-build.yml")).unwrap();
    let at = |text: &str| workflow.find(text).unwrap();
    assert!(at("cargo xtask release-notices --target") < at("- name: Pack the archive"));
    // Every signature is made after this workflow ends.
    assert!(at("cargo xtask release-licenses") < at("- name: Keep the files"));
    assert!(workflow.contains("mergus LICENSE NOTICES"));
    assert!(workflow.contains("mergus.exe LICENSE NOTICES"));
}

#[test]
fn mg_req_1631_1_the_text_of_the_isc_license_is_not_that_of_0bsd() {
    let entry = notices_of("0BSD", "zero-bsd").unwrap();
    assert!(entry.contains("License: 0BSD\nCopyright (C) 2024 One\n"));
    assert!(notices_of("ISC", "isc").is_ok());
    let failure = notices_of("0BSD", "isc").unwrap_err();
    assert!(failure.contains("has no text of `0BSD`"), "{failure}");
}

/// The crates of `Cargo.lock`, for every target of a release: a license whose text is not known
/// is found before the tag.
#[test]
fn mg_req_1631_1_the_notices_of_every_target_can_be_written() {
    let root = workspace::root().unwrap();
    let workflow = workspace::read(&root.join(".github/workflows/release-build.yml")).unwrap();
    let targets: Vec<&str> = workflow
        .lines()
        .filter_map(|line| line.trim().strip_prefix("- target: "))
        .collect();
    assert_eq!(targets.len(), 5, "{targets:?}");
    let written = root.join("target/tmp");
    std::fs::create_dir_all(&written).unwrap();
    let ui = written.join("notices-ui.json");
    std::fs::write(&ui, LIBRARIES).unwrap();
    let ui = ui.display().to_string();
    for target in targets {
        let output = written.join(format!("notices-{target}"));
        let shown = output.display().to_string();
        let args = ["--target", target, "--ui", &ui, "--output", &shown].map(str::to_owned);
        let result = run(&args).map_err(|failure| format!("{failure:?}"));
        assert_eq!(result, Ok(()), "{target}");
        let text = workspace::read(&output).unwrap();
        assert!(text.contains("\nadler2 "), "{target}");
        assert!(text.contains("\nconstant_time_eq "), "{target}");
        assert!(text.contains("CC0 1.0 Universal"), "{target}");
        assert!(text.contains("\nlit 3.3.3\n"), "{target}");
        std::fs::remove_file(&output).unwrap();
    }
}

#[test]
fn mg_req_1631_1_the_libraries_of_the_interface_have_their_entries() {
    let text = libraries(&Json::parse(LIBRARIES).unwrap()).unwrap();
    assert!(text.starts_with("\nThe interface inside the binary holds"));
    assert!(
        text.contains("\nlit 3.3.3\nLicense: BSD-3-Clause\nCopyright (c) 2017 Google LLC.\n---")
    );
    let without = LIBRARIES.replace("BSD-3-Clause", "");
    for wrong in ["[]", without.as_str()] {
        assert!(libraries(&Json::parse(wrong).unwrap()).is_err(), "{wrong}");
    }
}

#[test]
fn mg_req_1631_1_every_argument_of_the_notices_is_named() {
    let good = ["--target", "t", "--ui", "u", "--output", "o"];
    for flag in [0, 2, 4] {
        let mut args = good.map(str::to_owned);
        args[flag] = "--other".to_owned();
        let failure = format!("{:?}", run(&args).unwrap_err());
        assert!(failure.starts_with("usage: "), "{failure}");
    }
}

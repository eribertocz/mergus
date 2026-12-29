//! Tests of the release sheet on this repository and on the previous schema of
//! `xtask/fixtures/release_sheet/` (MG-REQ-1629, MG-REQ-1630).

mod command;

use std::fs;
use std::path::PathBuf;

use mergus_contracts::names;
use serde_json::{Value, json};

use super::sources::{Own, exit_codes, menura_range, sheet_toml};
use super::{PLATFORMS, Release, canonical, check_keys, keys, sha256, sheet, upgrade};
use crate::json::Json;
use crate::support::scratch;
use crate::workspace;

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

fn release_files(name: &str) -> PathBuf {
    let directory = scratch(name);
    for (platform, extension) in PLATFORMS {
        for end in [extension, "cdx.json"] {
            let file = format!("mergus-0.9.0-{platform}.{end}");
            fs::write(directory.join(file), platform).unwrap();
        }
    }
    directory
}

/// The sheet of version 0.9.0 with one file per name and the text the command writes.
fn written(name: &str) -> (Value, String) {
    let release = Release {
        version: "0.9.0",
        commit: COMMIT,
    };
    let root = workspace::root().unwrap();
    let text = canonical::write(&sheet(&root, &release_files(name), &release, own("")).unwrap());
    (serde_json::from_str(&text).unwrap(), text)
}

/// What `release/sheet.toml` says with `changes` as its `configuration_changes`.
fn own(changes: &str) -> Own {
    let content = format!(
        "fixes_advisories = []\nconfiguration_changes = [{changes}]\n\
         [resources]\nmemory_mib = 512\ndisk_mib = 1\n"
    );
    sheet_toml(&content).unwrap()
}

fn previous() -> Json {
    let root = workspace::root().unwrap();
    let path = root.join("xtask/fixtures/release_sheet/previous.schema.json");
    Json::parse(&workspace::read(&path).unwrap()).unwrap()
}

/// The one directory of `vendor/ornis/`.
fn pin() -> PathBuf {
    let root = workspace::root().unwrap();
    let mut pins = workspace::sorted_entries(&root.join("vendor/ornis")).unwrap();
    assert_eq!(pins.len(), 1);
    pins.remove(0)
}

#[test]
fn mg_req_1629_the_sheet_is_valid_against_the_pinned_schema() {
    let schema = workspace::read(&pin().join("release-sheet-1.schema.json")).unwrap();
    let schema: Value = serde_json::from_str(&schema).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let (sheet, _) = written("sheet-valid");
    let errors: Vec<String> = validator
        .iter_errors(&sheet)
        .map(|error| format!("{}: {error}", error.instance_path()))
        .collect();
    assert_eq!(errors, Vec::<String>::new());
}

#[test]
fn mg_req_1629_the_sheet_is_canonical_json() {
    let (sheet, text) = written("sheet-canonical");
    assert_eq!(text, mergus_contracts::canonical_json(&sheet));
    let odd = "\"\\\u{1}\u{8}\t\n\u{c}\r é😀";
    let value = Json::Object(vec![(odd.to_owned(), Json::String(odd.to_owned()))]);
    let expected = mergus_contracts::canonical_json(&json!({ odd: odd }));
    assert_eq!(canonical::write(&value), expected);
}

#[test]
fn mg_req_1629_the_sheet_names_the_release_and_its_files() {
    let (sheet, _) = written("sheet-files");
    assert_eq!(
        sheet["source"],
        json!({
            "repository": "https://github.com/eribertocz/mergus",
            "tag": "v0.9.0",
            "commit": COMMIT,
            "release_workflow": ".github/workflows/release.yml"
        })
    );
    let files = sheet["files"].as_array().unwrap();
    let names: Vec<&str> = files.iter().map(|f| f["name"].as_str().unwrap()).collect();
    assert!(names.is_sorted());
    assert_eq!(names.len(), 10);
    assert_eq!(
        files[0],
        json!({
            "name": "mergus-0.9.0-linux-arm64.cdx.json",
            "role": "bill_of_materials",
            "platform": "linux-arm64",
            "sha256": sha256(b"linux-arm64"),
            "size": 11
        })
    );
    assert_eq!(files[9]["name"], "mergus-0.9.0-windows-x86-64.zip");
    assert_eq!(files[9]["role"], "archive");
}

#[test]
fn mg_req_1629_a_missing_release_file_fails() {
    let directory = release_files("sheet-missing");
    fs::remove_file(directory.join("mergus-0.9.0-windows-x86-64.zip")).unwrap();
    let release = Release {
        version: "0.9.0",
        commit: COMMIT,
    };
    let root = workspace::root().unwrap();
    assert!(sheet(&root, &directory, &release, own("")).is_err());
}

#[test]
fn mg_req_1629_commands_configuration_and_state() {
    let (sheet, _) = written("sheet-commands");
    assert_eq!(
        sheet["commands"],
        json!({
            "version": ["--version"],
            "check_configuration":
                ["validate", "--project-file", "{configuration}", "--json"],
            "verify_backup": ["backup", "verify", "{source}", "--json"]
        })
    );
    let configuration = &sheet["configuration"];
    assert_eq!(
        configuration["reference"],
        "https://github.com/eribertocz/mergus/blob/v0.9.0/crates/mergus-project/schemas/\
         project.schema.json"
    );
    let bindings = configuration["bindings"].as_object().unwrap();
    assert_eq!(
        bindings.values().filter(|value| value.is_null()).count(),
        10
    );
    assert_eq!(bindings["tls_reload"], "none");
    let keys: Vec<&Value> = sheet["state"]
        .as_array()
        .unwrap()
        .iter()
        .map(|place| &place["configuration_key"])
        .collect();
    assert_eq!(
        json!(keys),
        json!([
            null,
            "raw.location",
            "gold.location",
            "ops.location",
            "cache.location"
        ])
    );
}

#[test]
fn mg_req_1629_every_exit_code_is_listed_on_its_own() {
    let (sheet, _) = written("sheet-exit-codes");
    let codes: Vec<u64> = sheet["exit_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["code"].as_u64().unwrap())
        .collect();
    let expected: Vec<u64> = (0..=7).chain(10..=19).collect();
    assert_eq!(codes, expected);
    assert_eq!(sheet["exit_codes"][0]["meaning"], "Success");
    assert!(exit_codes("## 2. Exit codes\n| a |\n|---|\n| x | Wrong |\n").is_err());
    assert!(exit_codes("## 1. Other\n| 0 | Success |\n").is_err());
}

#[test]
fn mg_req_1629_upgrade_reads_its_own_minor_version() {
    for (version, range) in [
        ("0.10.0", ">=0.10.0, <0.11.0"),
        ("1.2.3", ">=1.2.0, <1.3.0"),
    ] {
        let changes = own("{ renamed = \"a.b\", to = \"a.c\" }, { removed = \"d\" }");
        let upgrade = upgrade(version, changes.configuration_changes).unwrap();
        let upgrade = canonical::write(&upgrade);
        let upgrade: Value = serde_json::from_str(&upgrade).unwrap();
        assert_eq!(
            upgrade,
            json!({
                "reads_state_from": range,
                "migration": "none",
                "downgrade": "restore_only",
                "configuration_changes": [
                    {"key": "a.b", "change": "renamed", "replacement": "a.c"},
                    {"key": "d", "change": "removed", "replacement": null}
                ]
            })
        );
    }
    assert!(upgrade("next", Json::Null).is_err());
}

#[test]
fn mg_req_1629_a_key_gone_from_project_toml_fails() {
    let previous = previous();
    let found: Vec<String> = keys::keys(&previous).into_iter().collect();
    assert_eq!(
        found,
        [
            "gold",
            "gold.location",
            "limits",
            "limits.*.wall_time",
            "name",
            "sources",
            "sources[].path",
            "tree",
            "tree.child",
            "tree.leaf",
        ]
    );
    assert!(check_keys(&previous, &previous, &own("")).is_ok());
    let current = Json::parse(r#"{"properties": {"name": {}, "gold": {}}}"#).unwrap();
    let failure = format!(
        "{:?}",
        check_keys(&previous, &current, &own("")).unwrap_err()
    );
    assert!(failure.contains("`gold.location` of `project.toml` is gone"));
    assert!(!failure.contains("`name`"));
    assert!(check_keys(&Json::Null, &current, &own("")).is_err());
    // A key the sheet lists as renamed or removed may go; the others may not.
    let listed =
        own("{ renamed = \"gold.location\", to = \"store.location\" }, { removed = \"tree\" }");
    let failure = format!(
        "{:?}",
        check_keys(&previous, &current, &listed).unwrap_err()
    );
    assert!(!failure.contains("`gold.location`"), "{failure}");
    assert!(!failure.contains("`tree` "), "{failure}");
    assert!(failure.contains("`tree.leaf` of"), "{failure}");
}

#[test]
fn mg_req_1629_accepts_and_provides_follow_the_contract_names() {
    let (sheet, _) = written("sheet-contracts");
    let range = |name: &str| json!({"name": name, "versions": ">=1.0.0, <2.0.0"});
    assert_eq!(
        sheet["accepts"],
        json!([{
            "module": "menura",
            "versions": format!(">={}, <2.0.0", names::MENURA_VERSION),
            "contracts": [
                range(names::MENURA_INTEGRITY_CHECKS),
                range(names::MENURA_VALIDATION_REPORT),
                range(names::MENURA_MIGRATION_REPORT),
            ]
        }])
    );
    let provides = sheet["provides"].as_array().unwrap();
    let schemas = workspace::root().unwrap().join("schemas");
    let contracts = workspace::sorted_entries(&schemas).unwrap();
    let majors = contracts.iter().filter(|path| path.is_dir());
    let contracts: usize = majors
        .map(|path| workspace::sorted_entries(path).unwrap().len())
        .sum();
    for version in ["v1", "v2"] {
        let version = schemas
            .join("mergus_manifest")
            .join(version)
            .join("VERSION");
        let version = workspace::read(&version).unwrap();
        assert!(provides.contains(&json!({"name": "mergus_manifest", "version": version.trim()})));
    }
    assert_eq!(provides.len(), contracts + 2);
    for (name, version) in [
        (
            names::MENURA_CATALOG_SCHEMA,
            names::MENURA_CATALOG_SCHEMA_VERSION,
        ),
        (
            names::MENURA_CATALOG_STATE,
            names::MENURA_CATALOG_STATE_VERSION,
        ),
    ] {
        assert!(provides.contains(&json!({"name": name, "version": version})));
    }
    let plan = workspace::read(&schemas.join("mergus_plan/v1/VERSION")).unwrap();
    assert!(provides.contains(&json!({"name": "mergus_plan", "version": plan.trim()})));
}

#[test]
fn mg_req_1629_the_range_of_menura_is_the_one_the_program_accepts() {
    assert_eq!(menura_range(1, "1.7.0"), ">=1.7.0, <2.0.0");
    assert_eq!(menura_range(2, "2.0.1"), ">=2.0.1, <3.0.0");
}

#[test]
fn mg_req_1629_sheet_toml_holds_only_what_the_sheet_uses() {
    let valid = "fixes_advisories = [\"GHSA-1\"]\nconfiguration_changes = [{ removed = \"a\" }]\n[resources]\nmemory_mib = 512\ndisk_mib = 1\n";
    let own = sheet_toml(valid).unwrap();
    assert_eq!(
        own.resources.get("memory_mib").and_then(Json::as_u64),
        Some(512)
    );
    assert_eq!(own.fixes_advisories.items().len(), 1);
    assert!(own.changes("a") && !own.changes("b"));
    for wrong in [
        valid.replace("512", "0"),
        valid.replace("512", "\"512\""),
        valid.replace("disk_mib = 1", "disk_mib = 1\ncpu = 1"),
        valid.replace("[\"GHSA-1\"]", "[1]"),
        valid.replace("fixes_advisories", "fixes"),
        valid.replace("{ removed = \"a\" }", "\"a\""),
        valid.replace("removed", "renamed"),
        valid.replace("removed = \"a\"", "removed = \"a\", to = \"b\""),
        valid.replace("configuration_changes", "changes"),
        format!("other = 1\n{valid}"),
    ] {
        assert!(sheet_toml(&wrong).is_err(), "{wrong}");
    }
}

#[test]
fn mg_req_1630_the_pinned_ornis_files_are_those_of_source() {
    let pin = pin();
    let version = pin.file_name().unwrap().to_string_lossy().into_owned();
    let source = workspace::read(&pin.join("SOURCE")).unwrap();
    let lines: Vec<Vec<&str>> = source
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split(' ').collect())
        .collect();
    let value = |key: &str| lines.iter().find(|line| line[0] == key).unwrap();
    assert_eq!(
        value("repository")[1],
        "https://github.com/eribertocz/ornis"
    );
    assert_eq!(value("tag")[1], format!("v{version}"));
    assert_eq!(value("commit")[1].len(), 40);
    assert_eq!(value("archive")[1].len(), 64);
    assert_eq!(
        value("archive")[2],
        format!("ornis-{version}-linux-x86-64.tar.gz")
    );
    let mut files: Vec<&str> = Vec::new();
    for line in lines.iter().filter(|line| line[0] == "file") {
        assert_eq!(sha256(&fs::read(pin.join(line[2])).unwrap()), line[1]);
        files.push(line[2]);
    }
    files.push("SOURCE");
    files.sort_unstable();
    let name = |path: &PathBuf| path.file_name().unwrap().to_string_lossy().into_owned();
    let held: Vec<String> = workspace::sorted_entries(&pin)
        .unwrap()
        .iter()
        .map(name)
        .collect();
    assert_eq!(held, files);
}

#[test]
fn mg_req_1630_the_workflow_checks_the_delivery_between_signing_and_attaching() {
    let root = workspace::root().unwrap().join(".github/workflows");
    let build = [
        "cargo xtask release-sheet --directory",
        "- name: Write the checksums",
        "- name: Fetch and verify ornis-delivery",
        "check \"$GITHUB_WORKSPACE/dist\" --report",
        "- name: Keep the files",
    ];
    let release = [
        "uses: ./.github/workflows/release-build.yml",
        "- name: Attest every file",
        "- name: Verify every bundle",
        "check \"$GITHUB_WORKSPACE/dist\" --report",
        "- name: Attach the files to the release",
    ];
    for (name, steps) in [
        ("release-build.yml", &build[..]),
        ("release.yml", &release[..]),
    ] {
        let workflow = workspace::read(&root.join(name)).unwrap();
        let places: Vec<usize> = steps
            .iter()
            .map(|step| workflow.find(step).unwrap())
            .collect();
        assert!(places.is_sorted(), "{name}: {places:?}");
    }
}

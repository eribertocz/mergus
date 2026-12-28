//! MG-REQ-0299: Mergus is pinned to one Menura release, holds its schemas, probes the
//! program's version and checks every document Menura prints.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mergus_contracts::hash::sha256_hex;
use mergus_contracts::names::{
    MENURA_ARCHIVES, MENURA_INTEGRITY_CHECKS, MENURA_MIGRATION_REPORT, MENURA_PROGRAM,
    MENURA_REPOSITORY, MENURA_VALIDATION_REPORT, MENURA_VERSION,
};
use mergus_menura::{Document, Menura, MenuraError, read_output};
use mergus_ports::real::RealFileSystem;
use mergus_ports::{
    FileSystem, Operation, Place, PortError, PortName, Process, ProcessCommand, ProcessOutput,
};
use mergus_sim::SimEnvironment;
use serde_json::json;

/// The seven files of the vendored release, `SOURCE` included.
const VENDORED: [&str; 7] = [
    "LICENSE",
    "SOURCE",
    "catalog-schema.schema.json",
    "catalog-state.schema.json",
    "compile-error.schema.json",
    "integrity-checks.schema.json",
    "migration-report.schema.json",
];

/// A Menura program that answers every command with one output, or is missing.
struct FakeMenura {
    output: Option<ProcessOutput>,
    runs: Mutex<Vec<ProcessCommand>>,
}

impl FakeMenura {
    fn answering(code: i32, stdout: &serde_json::Value, stderr: &str) -> Self {
        Self {
            output: Some(ProcessOutput {
                code: Some(code),
                stdout: stdout.to_string().into_bytes(),
                stderr: stderr.as_bytes().to_vec(),
            }),
            runs: Mutex::new(Vec::new()),
        }
    }

    fn missing() -> Self {
        Self {
            output: None,
            runs: Mutex::new(Vec::new()),
        }
    }
}

impl Process for FakeMenura {
    fn run(&self, command: &ProcessCommand) -> Result<ProcessOutput, PortError> {
        if let Ok(mut runs) = self.runs.lock() {
            runs.push(command.clone());
        }
        self.output.clone().ok_or_else(|| {
            PortError::NotFound(Place::new(
                PortName::Process,
                Operation::Run,
                &command.program,
            ))
        })
    }
}

/// The sorted names of the entries of `dir`; none when it cannot be listed.
fn names_in(dir: &Path) -> Vec<String> {
    let entries = RealFileSystem.list_dir(dir).unwrap_or_default();
    let mut names: Vec<String> = entries.iter().map(|path| file_name(path)).collect();
    names.sort();
    names
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn migration_report(version: &str) -> serde_json::Value {
    json!({
        "contract": MENURA_MIGRATION_REPORT,
        "contract_version": "1.0.0",
        "producer": {
            "compiler_version": version,
            "ossie_normative": "0.1",
            "ossie_tracked_commit": "abcdef0",
            "tzdata_version": "2026a"
        },
        "changes": [],
        "model": {}
    })
}

fn compile_error(contract: &str, messages: &[&str]) -> serde_json::Value {
    let errors: Vec<_> = messages
        .iter()
        .map(|message| json!({"code": "E0B-07", "message": message, "location": null}))
        .collect();
    json!({"contract": contract, "contract_version": "1.2.0", "errors": errors, "warnings": []})
}

fn probe(menura: &FakeMenura) -> Result<String, MenuraError> {
    let environment = SimEnvironment::new([("PATH", "/fake/bin")], None);
    Menura::new(menura, &environment).probe_version(Path::new("model/ossie.yaml"))
}

/// MG-REQ-0299.1, .2: one version directory, equal to the pin, holding exactly the seven
/// files, each matching the SHA-256 that `SOURCE` gives for it.
#[test]
fn mg_req_0299_menura_pinned_and_checked() {
    let fs = RealFileSystem;
    assert_eq!(MENURA_VERSION, "1.7.0");
    let vendor = root().join("vendor/menura");
    assert_eq!(names_in(&vendor), [MENURA_VERSION]);
    let dir = vendor.join(MENURA_VERSION);
    assert_eq!(names_in(&dir), VENDORED);

    let source = String::from_utf8(fs.read(&dir.join("SOURCE")).unwrap()).unwrap();
    let lines: Vec<Vec<&str>> = source
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| line.split(' ').collect())
        .collect();
    let tag = format!("v{MENURA_VERSION}");
    assert_eq!(
        lines[0],
        ["repository", "https://github.com/eribertocz/menura"]
    );
    assert_eq!(lines[1], ["tag", tag.as_str()]);
    assert_eq!(lines[2][0], "commit");
    assert!(lines[2][1].len() == 40 && lines[2][1].chars().all(|c| c.is_ascii_hexdigit()));
    let mut listed = Vec::new();
    for line in &lines[3..] {
        let [kind, sum, copied, in_tag] = line.as_slice() else {
            panic!("malformed SOURCE line {line:?}");
        };
        assert_eq!(*kind, "file");
        let expected_in_tag = if *copied == "LICENSE" {
            "LICENSE".to_owned()
        } else {
            format!("spec/contracts/schemas/{copied}")
        };
        assert_eq!(*in_tag, expected_in_tag);
        assert_eq!(
            *sum,
            sha256_hex(&fs.read(&dir.join(copied)).unwrap()),
            "{copied}"
        );
        listed.push(*copied);
    }
    listed.push("SOURCE");
    listed.sort_unstable();
    assert_eq!(listed, VENDORED);
}

/// MG-REQ-0299.1, MG-REQ-0217.1: the pin, the program and the names Mergus reads.
#[test]
fn mg_req_0299_names_are_the_pinned_ones() {
    assert_eq!(MENURA_VERSION, "1.7.0");
    assert_eq!(MENURA_PROGRAM, "menura");
    assert_eq!(MENURA_MIGRATION_REPORT, "menura.migration_report");
    assert_eq!(MENURA_VALIDATION_REPORT, "menura.validation_report");
    assert_eq!(MENURA_INTEGRITY_CHECKS, "menura.integrity_checks");
    assert_eq!(MENURA_REPOSITORY, "https://github.com/eribertocz/menura");
    // The archives are those of the pin, one per platform, each with its own SHA-256.
    let mut sums: Vec<&str> = MENURA_ARCHIVES.iter().map(|archive| archive.3).collect();
    sums.sort_unstable();
    sums.dedup();
    assert_eq!(sums.len(), MENURA_ARCHIVES.len());
    for (_, _, file, sha256) in MENURA_ARCHIVES {
        assert!(
            file.starts_with(&format!("menura-{MENURA_VERSION}-")),
            "{file}"
        );
        assert!(sha256.len() == 64 && sha256.bytes().all(|c| c.is_ascii_hexdigit()));
    }
}

/// MG-REQ-0221.3: CI installs the pin by its archive, with the SHA-256 recorded in Mergus, which
/// the action `.github/actions/menura` reads from `names.rs`, and builds none of it.
#[test]
fn mg_req_0299_ci_installs_the_pin() {
    let read =
        |path: &str| String::from_utf8(RealFileSystem.read(&root().join(path)).unwrap()).unwrap();
    let pin = format!("\n  MENURA_VERSION: {MENURA_VERSION}\n");
    for workflow in ["ci.yml", "nightly.yml"] {
        assert!(read(&format!(".github/workflows/{workflow}")).contains(&pin));
    }
    let action = read(".github/actions/menura/action.yml");
    assert!(action.contains("crates/mergus-contracts/src/names.rs"));
    assert!(action.contains(r#"if [ "$found" != "$sha256" ]"#));
    // Only a release Mergus holds no archive of is built (MG-REQ-0217.2).
    let (before, _) = action.split_once("cargo install").unwrap();
    assert!(before.trim_end().ends_with("if [ -z \"$sha256\" ]; then"));
}

/// MG-REQ-0299.3, .4: `menura migrate --model <path>` on `PATH`; the version of its report
/// is accepted with the pin's major version and not older than the pin.
#[test]
fn mg_req_0299_version_probe() {
    let menura = FakeMenura::answering(0, &migration_report("1.7.0"), "");
    assert_eq!(probe(&menura).unwrap(), "1.7.0");
    let runs = menura.runs.lock().unwrap().clone();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].program, "menura");
    assert_eq!(runs[0].args, ["migrate", "--model", "model/ossie.yaml"]);
    assert!(
        runs[0]
            .env
            .contains(&("PATH".to_owned(), "/fake/bin".to_owned()))
    );

    let newer = FakeMenura::answering(0, &migration_report("1.10.3"), "");
    assert_eq!(probe(&newer).unwrap(), "1.10.3");

    for found in ["1.6.9", "1.3.0", "2.0.0", "0.9.0"] {
        let error = probe(&FakeMenura::answering(0, &migration_report(found), "")).unwrap_err();
        assert_eq!(error.code(), "MG-0206", "{found}");
        let message = error.to_string();
        assert!(
            message.contains(found) && message.contains("1.7.0"),
            "{message}"
        );
    }

    let error = probe(&FakeMenura::missing()).unwrap_err();
    assert_eq!(error.code(), "MG-0206");
    assert!(!error.to_string().contains("cargo"), "{error}");
    assert!(error.to_string().contains("1.7.0"), "{error}");
}

/// MG-REQ-0299.5, .6: a compile error, status 2, a document that fails its schema or has
/// another contract fail the command with `MG-0207`, naming it and Menura's message.
#[test]
fn mg_req_0299_failed_commands() {
    let compile = compile_error("menura.compile_error", &["model does not load", "second"]);
    let error = probe(&FakeMenura::answering(1, &compile, "")).unwrap_err();
    assert_eq!(error.code(), "MG-0207");
    let message = error.to_string();
    assert!(message.contains("menura migrate"), "{message}");
    assert!(
        message.contains("model does not load") && message.contains("second"),
        "{message}"
    );

    // Only status 1 is a compile error, and only one with its document (MG-REQ-0299.5).
    let not_compiled = |error: &MenuraError| matches!(error, MenuraError::Compile { .. });
    assert!(not_compiled(&error), "{error:?}");
    let other = json!({"contract": "menura.other"});
    for (code, document) in [(0, &compile), (1, &other)] {
        let error = probe(&FakeMenura::answering(code, document, "")).unwrap_err();
        assert!(!not_compiled(&error), "{error:?}");
    }

    let error = probe(&FakeMenura::answering(2, &json!(null), "cannot read model")).unwrap_err();
    assert_eq!(error.code(), "MG-0207");
    assert!(error.to_string().contains("cannot read model"), "{error}");

    let mut invalid = migration_report("1.7.0");
    invalid["producer"]
        .as_object_mut()
        .unwrap()
        .remove("compiler_version");
    let error = probe(&FakeMenura::answering(0, &invalid, "")).unwrap_err();
    assert_eq!(error.code(), "MG-0207");

    let other = compile_error(MENURA_VALIDATION_REPORT, &[]);
    let error = probe(&FakeMenura::answering(0, &other, "")).unwrap_err();
    assert_eq!(error.code(), "MG-0207");
}

/// MG-REQ-0299.5, .6: a validation report with errors and status 1 is a result, not a
/// failure; it is checked against the vendored schema and its contract all the same.
#[test]
fn mg_req_0299_validation_report_is_a_result() {
    let output = |code: i32, document: &serde_json::Value| ProcessOutput {
        code: Some(code),
        stdout: document.to_string().into_bytes(),
        stderr: Vec::new(),
    };
    let report = compile_error(MENURA_VALIDATION_REPORT, &["E0 not found"]);
    let read = read_output(Document::ValidationReport, "validate", &output(1, &report)).unwrap();
    assert_eq!(read, report);
    let clean = compile_error(MENURA_VALIDATION_REPORT, &[]);
    assert!(read_output(Document::ValidationReport, "validate", &output(0, &clean)).is_ok());

    let menura = FakeMenura::answering(1, &report, "");
    let environment = SimEnvironment::new([("PATH", "/fake/bin")], None);
    let schema = Path::new("schema.json");
    let found = Menura::at(&menura, &environment, "menura")
        .validate(Path::new("model.yaml"), schema)
        .unwrap();
    assert_eq!(found.errors.len(), 1, "{found:?}");

    let compile = compile_error("menura.compile_error", &["broken"]);
    let error =
        read_output(Document::ValidationReport, "validate", &output(1, &compile)).unwrap_err();
    assert_eq!(error.code(), "MG-0207");
    assert!(error.to_string().contains("menura validate"), "{error}");

    let error = read_output(
        Document::IntegrityChecks,
        "integrity-checks",
        &output(0, &clean),
    )
    .unwrap_err();
    assert_eq!(error.code(), "MG-0207");
    assert_eq!(
        Document::IntegrityChecks.contract(),
        MENURA_INTEGRITY_CHECKS
    );
}

//! What each fuzz target does with its bytes, when the public functions of the crates are
//! enough to reach the parser. The targets of this package and the test of `mergus-cli` that
//! replays their corpora share it, so an input that crashed once is replayed on every pull
//! request (MG-REQ-0158).
//!
//! Every function gives its bytes to the parser as the product does and drops the result: an
//! error is a right answer to a bad input, a panic never is.

use std::path::Path;

use mergus_engine_polars::{Step, execute_step, plan_step};
use mergus_menura::{Document, ValidationReport, read_output};
use mergus_ports::{CancelToken, FileSystem, PortError, ProcessOutput, Python, PythonTree};
use mergus_project::{
    parse_wall_time, read_configuration, read_layout, read_model_options, read_renames,
};
use mergus_sim::SimFileSystem;

/// The root of the project of every input.
const ROOT: &str = "/project";

/// The files of a project that hold TOML.
const TOML_FILES: [&str; 4] = [
    "project.toml",
    "sources/erp.toml",
    "models/mergus.toml",
    "ids.toml",
];

/// Reads `bytes` as each TOML file of a project, the others being valid.
pub fn project_toml(bytes: &[u8]) {
    for target in TOML_FILES {
        let files = SimFileSystem::new();
        let root = Path::new(ROOT);
        let written = [
            ("project.toml", &b"name = \"shop\"\n"[..]),
            ("models/orders.sql", b"SELECT 1 AS id\n"),
            (target, bytes),
        ];
        for (path, text) in written {
            write(&files, &root.join(path), text);
        }
        read_configuration(&files, root).ok();
        read_renames(&files, root).ok();
        if let Ok(layout) = read_layout(&files, root) {
            read_model_options(&files, root, &layout).ok();
        }
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        let _ = parse_wall_time(text);
    }
}

/// Reads `bytes` as the files the Python child of a Polars step leaves: the schema of its
/// plan, its result and its report.
pub fn polars_arrow(bytes: &[u8]) {
    const OK: &[u8] = b"{\"status\": \"ok\"}";
    for (arrow, status) in [(bytes, OK), (&b""[..], bytes)] {
        let files = SimFileSystem::new();
        let child = Child {
            files: &files,
            arrow,
            status,
        };
        let step = Step {
            model: "sales".to_owned(),
            step: "sales".to_owned(),
            module: Path::new(ROOT).join("models/sales.py"),
            lib: Path::new(ROOT).join("lib"),
        };
        let work = Path::new("/work");
        let cancel = CancelToken::new();
        plan_step(&child, &files, &step, &[], work, &cancel).ok();
        execute_step(&child, &files, &step, &[], work, &cancel).ok();
    }
}

/// Reads `bytes` as what each command of Menura prints, for each status it may exit with.
pub fn menura_documents(bytes: &[u8]) {
    let documents = [
        Document::MigrationReport,
        Document::ValidationReport,
        Document::IntegrityChecks,
    ];
    for (expected, code) in documents.into_iter().flat_map(|d| [(d, 0), (d, 1), (d, 2)]) {
        let output = ProcessOutput {
            code: Some(code),
            stdout: bytes.to_vec(),
            stderr: bytes.to_vec(),
        };
        if let Ok(document) = read_output(expected, "validate", &output) {
            let report = ValidationReport::read(&document);
            for finding in report.blocking(None) {
                let _ = finding.place();
            }
        }
    }
}

/// Writes a file and the directories above it.
fn write(files: &dyn FileSystem, path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        files.create_dir_all(parent).ok();
    }
    files.write(path, bytes).ok();
}

/// A Python child that leaves the bytes it is given in its working directory.
struct Child<'a> {
    files: &'a SimFileSystem,
    arrow: &'a [u8],
    status: &'a [u8],
}

impl Python for Child<'_> {
    fn parse(&self, _source: &str) -> Result<PythonTree, PortError> {
        Ok(PythonTree::default())
    }

    fn run_cancellable(
        &self,
        _script: &str,
        _args: &[String],
        current_dir: &Path,
        _cancel: &CancelToken,
    ) -> Result<ProcessOutput, PortError> {
        for (name, bytes) in [
            ("schema.arrow", self.arrow),
            ("output.arrow", self.arrow),
            ("status.json", self.status),
        ] {
            self.files.write(&current_dir.join(name), bytes)?;
        }
        Ok(ProcessOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        })
    }
}

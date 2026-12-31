//! What each fuzz target does with its bytes, when the public functions of the crates are
//! enough to reach the parser. The targets of this package and the test of `mergus-cli` that
//! replays their corpora share it, so an input that crashed once is replayed on every pull
//! request (MG-REQ-0158).
//!
//! Every function gives its bytes to the parser as the product does and drops the result: an
//! error is a right answer to a bad input, a panic never is.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

use arrow::array::RecordBatch;
use arrow::datatypes::SchemaRef;
use mergus_engine_polars::{Model, Output, execute_model, plan_model};
use mergus_menura::{Document, ValidationReport, read_output};
use mergus_ports::{CancelToken, FileSystem, PortError, ProcessOutput};
use mergus_project::{
    parse_wall_time, read_configuration, read_layout, read_model_options, read_renames,
};
use mergus_sim::{SimFileSystem, SimPython, WrittenModel};

/// The root of the project of every input.
const ROOT: &str = "/project";

/// A project of one model, with `bytes` as its file `path`.
fn project(path: &str, bytes: &[u8]) -> SimFileSystem {
    let files = SimFileSystem::new();
    let root = Path::new(ROOT);
    write(
        &files,
        &root.join("code/project.toml"),
        b"name = \"shop\"\n",
    );
    let model = WrittenModel::sql("gold.orders", &[], &["id: int32"], "SELECT 1 AS id\n");
    for (path, text) in model.files() {
        write(&files, &root.join(path), text.as_bytes());
    }
    write(&files, &root.join(path), bytes);
    files
}

/// Checks once that the project is one that the readers take, so that they reach the bytes.
static IS_READ: LazyLock<()> = LazyLock::new(|| {
    let root = Path::new(ROOT);
    let files = project("code/models/mergus.toml", b"[orders]\nevery = \"1 hour\"\n");
    read_configuration(&files, root).unwrap();
    let layout = read_layout(&files, root).unwrap();
    let options = read_model_options(&files, root, &layout).unwrap();
    assert_eq!(options.len(), 1);
});

/// Reads `bytes` as each TOML file of a project, the others being valid.
pub fn project_toml(bytes: &[u8]) {
    LazyLock::force(&IS_READ);
    let root = Path::new(ROOT);
    read_configuration(&project("code/project.toml", bytes), root).ok();
    read_configuration(&project("code/sources/erp.toml", bytes), root).ok();
    read_renames(&project("code/ids.toml", bytes), root).ok();
    let files = project("code/models/mergus.toml", bytes);
    if let Ok(layout) = read_layout(&files, root) {
        read_model_options(&files, root, &layout).ok();
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        let _ = parse_wall_time(text);
    }
}

/// Reads `bytes` as what the Python child of a Polars model says while it plans and while it
/// runs: as its whole output, as the Arrow stream of its result, and as its report.
pub fn polars_arrow(bytes: &[u8]) {
    const OK: &[u8] = b"{\"status\": \"ok\"}";
    let result = [frame(b'R', bytes), frame(b'S', OK)].concat();
    let work = Path::new("/work");
    let model = Model {
        name: "sales".to_owned(),
        module: Path::new(ROOT).join("models/sales.py"),
        lib: Path::new(ROOT).join("lib"),
        steps: Vec::new(),
    };
    for stdout in [bytes.to_vec(), result, frame(b'S', bytes)] {
        let files = SimFileSystem::new();
        write(&files, &model.module, b"");
        let python = SimPython::new();
        let output = ProcessOutput {
            code: Some(0),
            stdout,
            stderr: Vec::new(),
        };
        python.record_conversation(work.join("polars/sales"), output);
        let cancel = CancelToken::new();
        plan_model(&python, &files, &model, &BTreeMap::new(), work, &cancel).ok();
        execute_model(
            &python,
            &files,
            &model,
            &BTreeMap::new(),
            &mut Dropped,
            work,
            &cancel,
        )
        .ok();
    }
}

/// The frame `kind` of the child, with `body`.
fn frame(kind: u8, body: &[u8]) -> Vec<u8> {
    let length = u64::try_from(body.len()).unwrap_or(u64::MAX);
    [&[kind][..], &length.to_le_bytes(), body].concat()
}

/// A result nobody keeps.
struct Dropped;

impl Output for Dropped {
    fn start(&mut self, _schema: &SchemaRef) -> Result<(), PortError> {
        Ok(())
    }

    fn write(&mut self, _batch: &RecordBatch) -> Result<(), PortError> {
        Ok(())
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

/// Reads `bytes` as the body of each request that the server of `mergus ui` reads.
pub fn http_json(bytes: &[u8]) {
    let _ = mergus_http::read_session(bytes);
    let _ = mergus_http::read_run(bytes);
}

/// Writes a file and the directories above it.
fn write(files: &dyn FileSystem, path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        files.create_dir_all(parent).ok();
    }
    files.write(path, bytes).ok();
}

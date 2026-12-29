//! The benchmarks of the targets of `cli/performance.md` (MG-REQ-0109, MG-REQ-1341): each
//! starts the real binary, as a user does. `cargo xtask benchmarks` compares them with the
//! base of a pull request. That of completions comes with its command.

use std::path::{Path, PathBuf};

use divan::Bencher;
use mergus_ports::real::{RealFileSystem, RealProcess};
use mergus_ports::{
    FileSystem, PortError, Process, ProcessCommand, SqlText, quote_identifier, sql,
};

/// The models of the project that `validate` reads.
const MODELS: usize = 200;

/// The models of each layer of that project: each reads one of the layer before.
const LAYER: usize = 50;

fn main() {
    divan::main();
}

/// `mergus validate` of a project of 200 models, without sources.
#[divan::bench(sample_count = 40, sample_size = 1)]
fn validate_200_models(bencher: Bencher<'_, '_>) {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("benchmark-200-models");
    let written = write_project(&root);
    assert!(written.is_ok(), "cannot write the project: {written:?}");
    bencher.bench(|| succeeds(&root, "validate"));
}

/// `mergus plan` of a chain of 3,000 models: the longest walk of the graph of its size.
#[divan::bench(sample_count = 10, sample_size = 1)]
fn plan_chain_of_3000_models(bencher: Bencher<'_, '_>) {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("benchmark-3000-chain");
    let written = write_chain(&root);
    assert!(written.is_ok(), "cannot write the project: {written:?}");
    bencher.bench(|| succeeds(&root, "plan"));
}

/// `mergus validate` of 1,000 gold tables with `fresh`, each of which reads raw through the
/// same silver models.
#[divan::bench(sample_count = 10, sample_size = 1)]
fn validate_1000_fresh_gold_tables(bencher: Bencher<'_, '_>) {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("benchmark-1000-fresh");
    let written = write_fresh(&root);
    assert!(written.is_ok(), "cannot write the project: {written:?}");
    bencher.bench(|| succeeds(&root, "validate"));
}

/// `mergus --help`, in a folder without a project.
#[divan::bench(sample_count = 40, sample_size = 1)]
fn help(bencher: Bencher<'_, '_>) {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    bencher.bench(|| succeeds(&root, "--help"));
}

/// Runs the binary with one argument in `root`. A command that fails is not what is measured.
fn succeeds(root: &Path, argument: &str) {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: vec![argument.to_owned()],
        current_dir: Some(root.to_path_buf()),
        env: Vec::new(),
        clear_env: false,
    };
    let output = RealProcess.run(&command);
    assert!(
        matches!(&output, Ok(output) if output.code == Some(0)),
        "`mergus {argument}` failed: {output:?}"
    );
}

/// Writes a project of [`MODELS`] models in layers: the first holds its rows, and each model of
/// the others joins two models of the layer before.
fn write_project(root: &Path) -> Result<(), PortError> {
    let models = root.join("code/models");
    RealFileSystem.create_dir_all(&models)?;
    RealFileSystem.write(&root.join("code/project.toml"), b"name = \"benchmark\"\n")?;
    for model in 0..MODELS {
        let path = models.join(format!("{}.sql", name(model)));
        RealFileSystem.write(&path, sql(model).as_str().as_bytes())?;
    }
    Ok(())
}

/// Writes a project of 3,000 models, each of which reads the one before.
fn write_chain(root: &Path) -> Result<(), PortError> {
    let models = root.join("code/models");
    RealFileSystem.create_dir_all(&models)?;
    RealFileSystem.write(&root.join("code/project.toml"), b"name = \"benchmark\"\n")?;
    for model in 0..3_000_usize {
        let sql = match model.checked_sub(1) {
            Some(before) => sql!(
                "SELECT id FROM {before}\n",
                before = quote_identifier(&format!("stg_{before:04}"))
            ),
            None => sql!("SELECT 1::BIGINT AS id\n"),
        };
        let path = models.join(format!("stg_{model:04}.sql"));
        RealFileSystem.write(&path, sql.as_str().as_bytes())?;
    }
    Ok(())
}

/// Writes a project of 10 silver models in a chain that starts at raw, and 1,000 gold tables
/// with `fresh` that read the last one.
fn write_fresh(root: &Path) -> Result<(), PortError> {
    let gold = root.join("code/models/gold/shop");
    RealFileSystem.create_dir_all(&gold)?;
    RealFileSystem.create_dir_all(&root.join("code/sources"))?;
    RealFileSystem.write(&root.join("code/project.toml"), b"name = \"benchmark\"\n")?;
    let source = "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"erp\" }\n\
                  [tables.orders]\nkey = \"id\"\nincremental = \"at\"\n";
    RealFileSystem.write(&root.join("code/sources/erp.toml"), source.as_bytes())?;
    for model in 0..10_usize {
        let sql = match model.checked_sub(1) {
            Some(before) => sql!(
                "SELECT id FROM {before}\n",
                before = quote_identifier(&format!("stg_{before}"))
            ),
            None => sql!("SELECT id FROM raw.erp__orders\n"),
        };
        let path = root.join(format!("code/models/stg_{model}.sql"));
        RealFileSystem.write(&path, sql.as_str().as_bytes())?;
    }
    let mut options = String::new();
    for table in 0..1_000 {
        let name = format!("dim_{table:04}");
        options.push_str(&format!("[{name}]\nfresh = \"1 day\"\n"));
        let path = gold.join(format!("{name}.sql"));
        RealFileSystem.write(&path, b"SELECT id FROM stg_9\n")?;
    }
    RealFileSystem.write(&gold.join("mergus.toml"), options.as_bytes())
}

/// The name of a model: those of the last layer are gold, the others silver.
fn name(model: usize) -> String {
    let prefix = if model + LAYER < MODELS { "stg" } else { "dim" };
    format!("{prefix}_{model:03}")
}

/// The SQL of a model.
fn sql(model: usize) -> SqlText {
    let Some(first) = model.checked_sub(LAYER) else {
        return sql!(
            "SELECT id::BIGINT AS id, amount, ordered_on\nFROM (\n    VALUES\n        \
                (1, 10.50::DECIMAL(9, 2), DATE '2026-01-05')\n) AS orders \
                (id, amount, ordered_on)\n"
        );
    };
    let second = first / LAYER * LAYER + (first + 1) % LAYER;
    let [first, second] = [first, second].map(|model| quote_identifier(&name(model)));
    sql!(
        "WITH recent AS (\n    SELECT *\n    FROM {second}\n    WHERE ordered_on >= DATE \
         '2026-01-01'\n)\n\nSELECT\n    {first}.id,\n    max({first}.ordered_on) AS \
         ordered_on,\n    sum(coalesce({first}.amount, 0) + recent.amount)::DECIMAL(18, 2) AS \
         amount\nFROM {first}\nJOIN recent ON recent.id = {first}.id\nGROUP BY {first}.id\n",
        second,
        first
    )
}

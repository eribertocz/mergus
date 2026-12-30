//! The benchmarks of the targets of `cli/performance.md` (MG-REQ-0109, MG-REQ-1341): each
//! starts the real binary, as a user does. `cargo xtask benchmarks` compares them with the
//! base of a pull request. That of completions comes with its command.

use std::path::{Path, PathBuf};

use divan::Bencher;
use mergus_ports::real::{RealFileSystem, RealProcess};
use mergus_ports::{FileSystem, PortError, Process, ProcessCommand, quote_identifier, sql};
use mergus_sim::WrittenModel;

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
    let root = folder("benchmark-200-models");
    let written = write_project(&root);
    assert!(written.is_ok(), "cannot write the project: {written:?}");
    bencher.bench(|| succeeds(&root, "validate"));
}

/// `mergus plan` of a chain of 3,000 models: the longest walk of the graph of its size.
#[divan::bench(sample_count = 10, sample_size = 1)]
fn plan_chain_of_3000_models(bencher: Bencher<'_, '_>) {
    let root = folder("benchmark-3000-chain");
    let written = write_chain(&root);
    assert!(written.is_ok(), "cannot write the project: {written:?}");
    bencher.bench(|| succeeds(&root, "plan"));
}

/// `mergus validate` of 1,000 gold tables with `fresh`, each of which reads raw through the
/// same intermediate models.
#[divan::bench(sample_count = 10, sample_size = 1)]
fn validate_1000_fresh_gold_tables(bencher: Bencher<'_, '_>) {
    let root = folder("benchmark-1000-fresh");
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

/// The folder of the project `name`. The base of a comparison writes its own projects in the same
/// place, in the form of its files, so that these have a folder of their own.
fn folder(name: &str) -> PathBuf {
    let place = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    place.join("benchmarks-of-pauta").join(name)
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

/// Writes a project of `models` and of the other files `own` in `root`.
fn write_all(
    root: &Path,
    own: &[(&str, &str)],
    models: impl Iterator<Item = WrittenModel>,
) -> Result<(), PortError> {
    let project = ("code/project.toml", "name = \"benchmark\"\n");
    let own = own.iter().chain([&project]);
    let own = own.map(|(path, text)| ((*path).to_owned(), (*text).to_owned()));
    for (path, text) in own.chain(models.flat_map(|model| model.files())) {
        let path = root.join(path);
        RealFileSystem.create_dir_all(path.parent().unwrap_or(root))?;
        RealFileSystem.write(&path, text.as_bytes())?;
    }
    Ok(())
}

/// Writes a project of [`MODELS`] models in layers: the first holds its rows, and each model of
/// the others joins two models of the layer before.
fn write_project(root: &Path) -> Result<(), PortError> {
    write_all(root, &[], (0..MODELS).map(layered))
}

/// The model `at` of the chain `chain`, whose first one reads `from`: one that reads the one before.
fn link(chain: &str, at: usize, from: Option<&str>) -> WrittenModel {
    let named = |at: usize| format!("intermediate.{chain}_{at}");
    let before = at.checked_sub(1).map(named);
    let input = before.as_deref().or(from);
    let sql = match input.and_then(|input| input.split_once('.')) {
        Some((_, table)) => {
            sql!("SELECT id FROM {table}\n", table = quote_identifier(table))
        }
        None => sql!("SELECT 1::BIGINT AS id\n"),
    };
    let inputs: Vec<&str> = input.into_iter().collect();
    WrittenModel::sql(&named(at), &inputs, &["id: int64"], sql.as_str())
}

/// Writes a project of 3,000 models, each of which reads the one before.
fn write_chain(root: &Path) -> Result<(), PortError> {
    write_all(root, &[], (0..3_000).map(|at| link("link", at, None)))
}

/// Writes a project of 10 intermediate models in a chain that starts at raw, and 1,000 gold tables
/// with `fresh` that read the last one.
fn write_fresh(root: &Path) -> Result<(), PortError> {
    let source = "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"erp\" }\n\
                  [tables.orders]\nkey = \"id\"\nincremental = \"at\"\n";
    let gold = "code/models/gold/shop";
    let tables = 0..1_000;
    let mut options = String::new();
    for table in tables.clone() {
        options.push_str(&format!("[dim_{table:04}]\nfresh = \"1 day\"\n"));
    }
    let columns = ["id: int64"];
    let raw = WrittenModel::external("raw.orders", &columns);
    let read = tables.map(|table| {
        let name = format!("gold.shop.dim_{table:04}");
        let sql = "SELECT id FROM step_9\n";
        WrittenModel::sql(&name, &["intermediate.step_9"], &columns, sql).at(gold)
    });
    let steps = (0..10).map(|at| link("step", at, Some("raw.orders")));
    let own = [
        ("code/sources/erp.toml", source),
        ("code/models/gold/shop/mergus.toml", options.as_str()),
    ];
    write_all(root, &own, std::iter::once(raw).chain(steps).chain(read))
}

/// The name of a model: those of the last layer are gold, the others intermediate.
fn name(model: usize) -> String {
    if model + LAYER < MODELS {
        format!("intermediate.step_{model:03}")
    } else {
        format!("gold.shop.dim_{model:03}")
    }
}

/// The model `at` of the layers.
fn layered(at: usize) -> WrittenModel {
    let columns = ["id: int64", "amount: decimal(18,2)", "ordered_on: date"];
    let Some(first) = at.checked_sub(LAYER) else {
        let sql = "SELECT id::BIGINT AS id, amount, ordered_on\nFROM (\n    VALUES\n        \
                   (1, 10.50::DECIMAL(9, 2), DATE '2026-01-05')\n) AS orders \
                   (id, amount, ordered_on)\n";
        return WrittenModel::sql(&name(at), &[], &columns, sql);
    };
    let second = first / LAYER * LAYER + (first + 1) % LAYER;
    let read = [first, second].map(name);
    let inputs = read.each_ref().map(String::as_str);
    let [first, second] = inputs.map(|input| {
        let table = input.rsplit_once('.').map_or(input, |(_, table)| table);
        quote_identifier(table)
    });
    let sql = sql!(
        "WITH recent AS (\n    SELECT *\n    FROM {second}\n    WHERE ordered_on >= DATE \
         '2026-01-01'\n)\n\nSELECT\n    {first}.id,\n    max({first}.ordered_on) AS \
         ordered_on,\n    sum(coalesce({first}.amount, 0) + recent.amount)::DECIMAL(18, 2) AS \
         amount\nFROM {first}\nJOIN recent ON recent.id = {first}.id\nGROUP BY {first}.id\n",
        second,
        first
    );
    WrittenModel::sql(&name(at), &inputs, &columns, sql.as_str())
}

//! MG-REQ-0707.1: the rows of a kept result are read, and checked, only when a step to compute,
//! a test or a publication reads them. The bytes read are counted, never the time.
// size: one harness: the results a run keeps, and each command that reads them

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{
    Database, Entry, FileLock, FileSystem, PortError, SeekRead, quote_integer, sql,
};
use mergus_sim::{SimFileSystem, WrittenModel};

use super::publish::{lake, published, publishing, run_on};
use super::{Outcome, PROJECT, ROOT, declare, extended, project, storing, work};

/// The bytes read of the result files.
type Bytes = Arc<AtomicU64>;

/// A file system that counts the bytes read of each `result.arrow`.
struct Counted<'f> {
    files: &'f SimFileSystem,
    bytes: Bytes,
}

/// A result file, whose bytes are counted as they are read.
struct Rows(Box<dyn SeekRead>, Bytes);

impl Read for Rows {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = self.0.read(buffer)?;
        self.1.fetch_add(read as u64, Ordering::Relaxed);
        Ok(read)
    }
}

impl Seek for Rows {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(to)
    }
}

impl FileSystem for Counted<'_> {
    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        let file = self.files.open(path)?;
        if path.ends_with("result.arrow") {
            return Ok(Box::new(Rows(file, Arc::clone(&self.bytes))));
        }
        Ok(file)
    }
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        let bytes = self.files.read(path)?;
        if path.ends_with("result.arrow") {
            self.bytes.fetch_add(bytes.len() as u64, Ordering::Relaxed);
        }
        Ok(bytes)
    }
    fn create(&self, path: &Path) -> Result<Box<dyn Write + Send>, PortError> {
        self.files.create(path)
    }
    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.files.write(path, contents)
    }
    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.files.write_new(path, contents)
    }
    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        self.files.lock(path)
    }
    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.files.remove_file(path)
    }
    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.files.remove_dir_all(path)
    }
    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.files.rename(from, to)
    }
    fn rename_dir(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.files.rename_dir(from, to)
    }
    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.files.create_dir_all(path)
    }
    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.files.list_dir(path)
    }
    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.files.exists(path)
    }
    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        self.files.entry(path)
    }
}

/// Runs `mergus run` on `files`, drawing identifiers from `seed`; returns how it ended and the
/// bytes of results it read.
fn counted(files: &SimFileSystem, database: &dyn Database, seed: u64) -> (Outcome, u64) {
    counted_as(files, database, seed, &["run", "--json"])
}

/// [`counted`] for `mergus <args>`.
fn counted_as(
    files: &SimFileSystem,
    database: &dyn Database,
    seed: u64,
    args: &[&str],
) -> (Outcome, u64) {
    let bytes = Bytes::default();
    let counted = Counted {
        files,
        bytes: Arc::clone(&bytes),
    };
    let outcome = run_on(&counted, database, seed, args);
    let found = outcome.of("diagnostic");
    assert_eq!(outcome.exit, 0, "{found:?} {}", outcome.stderr);
    let read = bytes.load(Ordering::Relaxed);
    (outcome, read)
}

/// The models `outcome` computed, sorted.
fn computed(outcome: &Outcome) -> Vec<String> {
    let started = outcome.of("step_started");
    let models = started.iter().map(|event| event["model"].as_str().unwrap());
    let mut models: Vec<String> = models.map(str::to_owned).collect();
    models.sort();
    models
}

/// The result file of `model`, which the run of `outcome` computed.
pub(super) fn result(outcome: &Outcome, model: &str) -> PathBuf {
    let started = outcome.of("step_started");
    let step = started.iter().find(|step| step["model"] == model).unwrap();
    work("candidates")
        .join(step["step_id"].as_str().unwrap())
        .join("result.arrow")
}

/// Changes one byte in the middle of the file `path`, whose end still opens; returns what it
/// held.
pub(super) fn damage(files: &SimFileSystem, path: &Path) -> Vec<u8> {
    let whole = files.read(path).unwrap();
    let mut damaged = whole.clone();
    let middle = damaged.len() / 2;
    damaged[middle] ^= 0xff;
    files.write(path, &damaged).unwrap();
    whole
}

/// A chain `stg`, `mid`, `top` and a model `other` that reads `stg`, of `rows` rows each.
fn chain(rows: usize) -> SimFileSystem {
    let stg = sql!(
        "SELECT n FROM range({rows}) AS r(n)",
        rows = quote_integer(rows)
    );
    storing(project(&[
        ("code/project.toml", PROJECT),
        (
            "code/models/stg.model.yaml",
            "pauta: 1\nname: intermediate.stg\ncode: {duckdb: stg.sql}\ncolumns: {\"n\": int64}\n",
        ),
        ("code/models/stg.sql", stg.as_str()),
        (
            "code/models/mid.model.yaml",
            "pauta: 1\nname: intermediate.mid\ninputs: {stg: intermediate.stg}\n\
             code: {duckdb: mid.sql}\ncolumns: {\"n\": int64}\n",
        ),
        ("code/models/mid.sql", "SELECT n + 1 AS n FROM stg"),
        (
            "code/models/top.model.yaml",
            "pauta: 1\nname: intermediate.top\ninputs: {mid: intermediate.mid}\n\
             code: {duckdb: top.sql}\ncolumns: {\"n\": int64}\n",
        ),
        ("code/models/top.sql", "SELECT n + 1 AS n FROM mid"),
        (
            "code/models/other.model.yaml",
            "pauta: 1\nname: intermediate.other\ninputs: {stg: intermediate.stg}\n\
             code: {duckdb: other.sql}\ncolumns: {\"n\": int64}\n",
        ),
        ("code/models/other.sql", "SELECT n - 1 AS n FROM stg"),
    ]))
}

/// A DuckDB in memory.
fn memory() -> RealDatabase {
    extended()
}

#[test]
fn mg_req_1355_an_unchanged_run_reads_no_rows_of_a_result() {
    let mut read = Vec::new();
    for rows in [5_000, 20_000] {
        let files = chain(rows);
        counted(&files, &memory(), 1);
        let (again, bytes) = counted(&files, &memory(), 2);
        assert!(computed(&again).is_empty(), "{again:?}");
        assert!(bytes < rows as u64 * 8, "{bytes} bytes of {rows} rows");
        read.push(bytes);
    }
    // The same end of the same number of files.
    assert!(read[1] < read[0] * 2, "{read:?}");
}

#[test]
fn mg_req_0707_only_the_results_read_are_checked() {
    let files = chain(5_000);
    let (first, _) = counted(&files, &memory(), 3);
    let (stg, other) = (
        result(&first, "intermediate.stg"),
        result(&first, "intermediate.other"),
    );
    damage(&files, &stg);
    damage(&files, &other);
    let damaged = files.read(&other).unwrap();

    // Nothing reads them: nothing is computed, and nobody finds out.
    let (again, _) = counted(&files, &memory(), 4);
    assert!(computed(&again).is_empty(), "{again:?}");

    // `mid` changes and reads `stg`: its file goes, and its table in the store has the rows. No step
    // reads `other`.
    let mid = Path::new(ROOT).join("code/models/mid.sql");
    files.write(&mid, b"SELECT n + 2 AS n FROM stg").unwrap();
    let (changed, _) = counted(&files, &memory(), 5);
    assert_eq!(
        computed(&changed),
        ["intermediate.mid", "intermediate.top"],
        "{changed:?}"
    );
    assert!(!files.exists(&stg).unwrap());
    assert_eq!(files.read(&other).unwrap(), damaged);
    // The plan shown is the one executed.
    let ready = changed.of("plan_ready");
    assert_eq!(ready.len(), 1);
    let steps = ready[0]["steps"].as_array().unwrap();
    let step = steps
        .iter()
        .find(|step| step["model"] == "intermediate.stg")
        .unwrap();
    assert_eq!(step["action"], "skip");
}

#[test]
fn mg_req_0707_a_result_to_publish_is_checked() {
    let Some((gold, database)) = lake("kept-results") else {
        return;
    };
    for folder in ["first/data", "second/data"] {
        RealFileSystem.create_dir_all(&gold.join(folder)).unwrap();
    }
    let files = publishing(&gold.join("first"));
    let (first, _) = counted(&files, &database, 6);
    let orders = result(&first, "gold.sales.orders");
    let whole = damage(&files, &orders);

    // The gold tables are the published ones: their results are not read again.
    let (again, _) = counted(&files, &database, 7);
    assert!(computed(&again).is_empty(), "{again:?}");
    assert_ne!(files.read(&orders).unwrap(), whole);

    // Another store, where nothing was published, holds none of them: the run reads the results to
    // publish them.
    files
        .remove_dir_all(&Path::new(ROOT).join("mergus/published"))
        .unwrap();
    let toml = files
        .read(&Path::new(ROOT).join("code/project.toml"))
        .unwrap();
    let toml = String::from_utf8(toml).unwrap().replace("first", "second");
    files
        .write(&Path::new(ROOT).join("code/project.toml"), toml.as_bytes())
        .unwrap();
    let (moved, _) = counted(&files, &database, 8);
    // The tables of `intermediate` were in the other store.
    assert_eq!(
        computed(&moved),
        [
            "gold.sales.orders",
            "intermediate.not_gold",
            "intermediate.stg_orders"
        ],
        "{moved:?}"
    );
    assert_eq!(files.read(&orders).unwrap(), whole);
    let manifest = published(&files).unwrap();
    assert_eq!(manifest.tables.len(), 2);
}

/// MG-REQ-0803.3: so is one whose blocking tests did not run yet, as its run failed before.
#[test]
fn mg_req_0707_a_damaged_result_to_test_is_computed_again() {
    let Some((gold, database)) = lake("kept-unproved") else {
        return;
    };
    let files = publishing(&gold);
    let required = ["id: {type: int32, required: true}"];
    let stg = ["intermediate.stg_orders"];
    let orders = "SELECT id FROM stg_orders";
    let orders = WrittenModel::sql("gold.sales.orders", &stg, &required, orders);
    let sales = ["gold.sales.orders"];
    let stop = "SELECT CAST('x' AS INT) AS id FROM orders";
    let stop = WrittenModel::sql("intermediate.stop", &sales, &["id: int32"], stop);
    declare(&files, &[orders.at("code/models/gold/sales"), stop]);
    let failed = run_on(&files, &database, 22, &["run", "--json"]);
    assert_ne!(failed.exit, 0, "{failed:?}");
    let orders = result(&failed, "gold.sales.orders");
    let mark = orders.with_file_name("unproved").join("gold.sales.orders");
    assert!(files.exists(&mark).unwrap());
    let whole = damage(&files, &orders);

    let stop = Path::new(ROOT).join("code/models/stop.sql");
    files.write(&stop, b"SELECT id FROM orders").unwrap();
    let (ran, _) = counted(&files, &database, 23);
    assert!(
        computed(&ran).contains(&"gold.sales.orders".to_owned()),
        "{:?}",
        computed(&ran)
    );
    assert_eq!(files.read(&orders).unwrap(), whole);
}

#[test]
fn mg_req_0707_a_damaged_result_of_a_model_left_out_stops_the_run() {
    let Some((gold, database)) = lake("kept-left-out") else {
        return;
    };
    let files = publishing(&gold);
    let extra = Path::new(ROOT).join("code/models/extra.sql");
    let sql = "SELECT id FROM orders";
    let sales = ["gold.sales.orders"];
    let model = WrittenModel::sql("intermediate.extra", &sales, &["id: int32"], sql);
    declare(&files, &[model]);
    let (first, _) = counted(&files, &database, 9);
    files
        .write(&extra, b"SELECT id + 1 AS id FROM orders")
        .unwrap();
    let orders = result(&first, "gold.sales.orders");
    damage(&files, &orders);

    // `orders` is published and not selected: it has no result now, and nothing is computed.
    let ran = run_on(
        &files,
        &database,
        10,
        &["run", "intermediate.extra", "--json"],
    );
    assert_eq!(ran.exit, 1, "{ran:?}");
    assert_eq!(ran.of("diagnostic")[0]["code"], "MG-0720", "{ran:?}");
    assert!(computed(&ran).is_empty(), "{ran:?}");
    assert!(!files.exists(&orders).unwrap());
    // A run of both computes it again.
    let (both, _) = counted(&files, &database, 11);
    assert_eq!(computed(&both), ["gold.sales.orders", "intermediate.extra"]);
}

#[test]
fn mg_req_0707_a_preview_checks_the_results_it_reads() {
    let files = chain(5);
    let (first, _) = counted(&files, &memory(), 12);
    let preview = |seed: u64| {
        let ran = run_on(
            &files,
            &memory(),
            seed,
            &["preview", "intermediate.top", "--json"],
        );
        assert_eq!(ran.exit, 0, "{ran:?}");
        ran.events().last().unwrap()["result"]["preview"].clone()
    };
    let rows = preview(13);
    assert_eq!(rows["row_count"], 5, "{rows}");

    // The result shown, which a run left, is damaged: the preview computes it, and leaves that
    // of the run.
    let top = result(&first, "intermediate.top");
    damage(&files, &top);
    let damaged = files.read(&top).unwrap();
    assert_eq!(preview(14), rows);
    assert_eq!(files.read(&top).unwrap(), damaged);

    // So is the one the preview kept: it is computed once more.
    let previews = work("previews/intermediate.top");
    let kept = files.list_dir(&previews).unwrap();
    let results = kept.iter().map(|folder| folder.join("result.arrow"));
    let kept: Vec<PathBuf> = results.filter(|file| files.exists(file).unwrap()).collect();
    assert!(!kept.is_empty());
    for file in &kept {
        damage(&files, file);
    }
    assert_eq!(preview(15), rows);
}

#[test]
fn mg_req_1355_a_preview_reads_only_the_results_it_needs() {
    let files = chain(5_000);
    counted(&files, &memory(), 16);
    // `mid` is made from the rows of `stg`, and `top` from those of `mid` alone.
    let mut read = Vec::new();
    for (seed, model) in [(17, "intermediate.mid"), (18, "intermediate.top")] {
        let args = ["preview", model, "--json"];
        read.push(counted_as(&files, &memory(), seed, &args).1);
    }
    assert!(read[1] < read[0] + read[0] / 8, "{read:?}");
}

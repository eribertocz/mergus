//! MG-REQ-1355.1: `validate`, `ls`, `plan` and one turn of the scheduler read and parse each
//! file of the project once, counted on two sizes.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use mergus_ports::real::RealSqlParser;
use mergus_ports::{
    CancelToken, Entry, FileLock, FileSystem, PortError, SqlParser, SqlText, quote_identifier,
    quote_integer, sql,
};
use mergus_sim::{SimFileSystem, SimKeychain, SimPythonInstaller, SimRandom, WrittenModel};

use crate::tests::{NoInput, ROOT, Setup, declare, extended, project};

thread_local! {
    /// How many times each text was parsed on this thread.
    static PARSED: RefCell<BTreeMap<String, usize>> = const { RefCell::new(BTreeMap::new()) };
}

/// The real parser, which counts what it parses.
pub(crate) struct Counting(RealSqlParser);

impl Counting {
    pub(crate) fn new() -> Self {
        Self(RealSqlParser::new())
    }
}

impl SqlParser for Counting {
    fn parse(&self, sql: &str) -> Result<String, PortError> {
        PARSED.with_borrow_mut(|parsed| *parsed.entry(sql.to_owned()).or_default() += 1);
        self.0.parse(sql)
    }

    fn parse_select_list(&self, expression: &str) -> Result<String, PortError> {
        let expression_text = SqlText::external(expression);
        let text = sql!("SELECT {expression_text}", expression_text).into();
        PARSED.with_borrow_mut(|parsed| *parsed.entry(text).or_default() += 1);
        self.0.parse_select_list(expression)
    }
}

/// A file system that counts the reads of each file, and cancels `stop` when it reads
/// the gold models for the last of `turns`, or after more writes than those turns need.
struct Counted {
    files: SimFileSystem,
    reads: Mutex<BTreeMap<PathBuf, usize>>,
    turns: usize,
    writes: AtomicUsize,
    /// Whether the scheduler has its lock: what it reads from then on is its turns.
    is_turn: AtomicBool,
    stop: CancelToken,
}

impl FileSystem for Counted {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        let mut reads = self.reads.lock().unwrap();
        let times = reads.entry(path.to_path_buf()).or_default();
        *times += 1;
        let is_turn = self.is_turn.load(Ordering::Relaxed);
        if is_turn
            && *times == self.turns
            && path.starts_with(Path::new(ROOT).join("code/models/gold"))
        {
            self.stop.cancel();
        }
        self.files.read(path)
    }
    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        if self.writes.fetch_add(1, Ordering::Relaxed) > 100 {
            self.stop.cancel();
        }
        self.files.write(path, contents)
    }
    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.files.write_new(path, contents)
    }
    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        // The scheduler takes its lock once it started: what it reads after is its turn.
        if path.ends_with("schedule/prod.lock") {
            self.reads.lock().unwrap().clear();
            self.is_turn.store(true, Ordering::Relaxed);
        }
        self.files.lock(path)
    }
    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.files.remove_file(path)
    }
    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.files.rename(from, to)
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

/// A project of `count` models in a chain that starts at raw, then `count` gold tables that
/// read the last one, half of them with `fresh`.
fn shop(count: usize) -> SimFileSystem {
    let fresh: String = (0..count / 2)
        .map(|at| format!("[g{at:03}]\nfresh = \"1 day\"\n"))
        .collect();
    let files = project(&[
        ("code/project.toml", "name = \"sales\"\n"),
        (
            "code/sources/erp.toml",
            "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"erp\" }\n[tables.orders]\n\
             key = \"id\"\nincremental = \"at\"\n",
        ),
        ("code/models/gold/sales/mergus.toml", &fresh),
    ]);
    let mut models = vec![WrittenModel::external("raw.orders", &["id: int64"])];
    for at in 0..count {
        let from = match at {
            0 => "raw.orders".to_owned(),
            _ => format!("intermediate.m{:03}", at - 1),
        };
        let last = format!("intermediate.m{:03}", count - 1);
        let local = |table: &str| quote_identifier(table.rsplit('.').next().unwrap_or_default());
        models.push(WrittenModel::sql(
            &format!("intermediate.m{at:03}"),
            &[&from],
            &["id: int64"],
            sql!("SELECT * FROM {from}\n", from = local(&from)).as_str(),
        ));
        let gold = sql!(
            "SELECT *, {at} AS g FROM {last}\n",
            at = quote_integer(at),
            last = local(&last)
        );
        models.push(
            WrittenModel::sql(
                &format!("gold.sales.g{at:03}"),
                &[&last],
                &["id: int64", "g: int32"],
                gold.as_str(),
            )
            .at("code/models/gold/sales"),
        );
    }
    declare(&files, &models);
    files
}

/// Pauses the schedule of the project in `files`.
fn pause(files: &SimFileSystem, operations: &super::ops::FileOps) -> super::Outcome {
    let setup = Setup {
        files,
        cwd: ROOT,
        args: &["schedule", "pause"],
        vars: &[],
        random: &SimRandom::new(6),
        seed: 6,
        input: None,
        terminal: false,
    };
    setup.run_with_ops_and_database(operations, &extended())
}

/// Runs `args` on a project of `count` models of each kind until `turns` turns of the scheduler end, and
/// returns the reads of each file of the project and the parses of each text.
fn counted(
    count: usize,
    args: &[&str],
    turns: usize,
) -> (BTreeMap<PathBuf, usize>, BTreeMap<String, usize>) {
    let files = Counted {
        files: shop(count),
        reads: Mutex::default(),
        turns,
        writes: AtomicUsize::new(0),
        is_turn: AtomicBool::new(false),
        stop: CancelToken::new(),
    };
    let operations = super::ops::FileOps::new();
    if args == ["schedule"] {
        // A turn of a paused schedule reads what any other does, and starts no run.
        let paused = pause(&files.files, &operations);
        assert_eq!(paused.exit, 0, "{paused:?}");
    }
    PARSED.take();
    let random = SimRandom::new(7);
    let setup = Setup {
        files: &files,
        cwd: ROOT,
        args,
        vars: &[],
        random: &random,
        seed: 7,
        input: None,
        terminal: false,
    };
    let database = extended();
    let python = SimPythonInstaller::new(&files);
    let outcome = setup.run_all_ports(
        None,
        (&SimKeychain::new(), &NoInput),
        Some(&database),
        files.stop.clone(),
        (&super::publish::FakeMenura, &python),
        &operations,
    );
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let mut reads = files.reads.into_inner().unwrap();
    reads.retain(|path, _| path.starts_with(Path::new(ROOT).join("code")));
    (reads, PARSED.take())
}

#[test]
fn mg_req_1355_work_grows_with_the_change_in_the_files_of_a_project() {
    for args in [&["validate"][..], &["ls"], &["plan"], &["schedule"]] {
        for count in [3, 12] {
            let (reads, parsed) = counted(count, args, 1);
            let models = reads
                .keys()
                .filter(|path| path.extension().is_some_and(|it| it == "sql"));
            assert!(models.count() >= 2 * count, "{args:?}: {reads:?}");
            let again: Vec<_> = reads.iter().filter(|(_, n)| **n > 1).collect();
            assert!(again.is_empty(), "{args:?} reads {again:?}");
            let again: Vec<_> = parsed.iter().filter(|(_, n)| **n > 1).collect();
            assert!(again.is_empty(), "{args:?} parses {again:?}");
        }
    }
}

/// The scheduler sees at each turn what changed in the project since the one before.
#[test]
fn mg_req_1355_each_turn_reads_the_project_again() {
    let (reads, parsed) = counted(3, &["schedule"], 2);
    assert!(reads.len() >= 9, "{reads:?}");
    assert!(reads.values().all(|n| *n == 2), "{reads:?}");
    assert!(parsed.values().all(|n| *n == 2), "{parsed:?}");
}

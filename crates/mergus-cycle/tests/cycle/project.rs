//! A cycle on a project, from what a command asks of it to its results (MG-REQ-0701): a machine
//! whose stages are called one after the other, and all that each one gives, compared whole with
//! a snapshot.

mod breaking;
mod computed;
mod examples;
mod in_place;
mod moved;
mod named;
mod places;
mod planned;
mod polars;
mod raw_first;
mod served;
mod shared;
mod shown;
mod story;
mod told;
mod versions;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mergus_cycle::{
    Asked, CycleError, CyclePorts, Limits, Loading, ProjectView, ReadPorts, Reuse, Run, Stage,
    StepRequest, Stop, WorkContext, check_run, plan_run, preview_step, raw_inputs, read_project,
    reused, run_stages, selected, stores,
};
use mergus_ports::real::{
    RealDatabase, RealEnvironment, RealFileSystem, RealPython, RealRandom, RealSqlParser,
};
use mergus_ports::{
    CancelToken, Database as _, DatabaseLocation, Environment as _, Extension, FileSystem,
    PortError, Python, Random as _, SqlText, Timestamp,
};
use mergus_project::read_configuration;
use mergus_publish::publication_target;
use mergus_sim::{ClockFaults, SimClock, SimEnvironment, SimKeychain, SimRandom};

use story::{Told, lines, named_hashes, shown, steps};

/// 2026-11-22T23:15:14Z.
const START: i128 = 1_795_389_314_000_000_000;

/// Compares all that happened on `$machine` with the snapshot `$name`.
macro_rules! assert_story {
    ($machine:expr, $name:literal) => {
        insta::with_settings!({prepend_module_to_snapshot => false, omit_expression => true}, {
            insta::assert_snapshot!($name, $machine.story());
        });
    };
}
use assert_story;

/// A machine with a project.
struct Machine {
    files: RealFileSystem,
    environment: SimEnvironment,
    keychain: SimKeychain,
    clock: Arc<SimClock>,
    random: SimRandom,
    parser: RealSqlParser,
    database: RealDatabase,
    /// The directory of its project, sources and stores.
    directory: PathBuf,
    /// The environment its commands name.
    env: &'static str,
    /// The Python of its `.py` models, for the tests that have some.
    python: Option<RealPython>,
    /// Set before a run to cancel it.
    cancel: CancelToken,
    /// Whether the next runs are cancelled when their steps start.
    interrupted: bool,
    limits: Limits,
    /// The tables of raw that its runs go on without.
    without: BTreeSet<String>,
    /// The tables whose changes a person accepts.
    accepted: BTreeSet<String>,
    runs: u8,
    story: RefCell<String>,
}

impl Machine {
    /// A machine whose project holds `entries`, each a path and its text; `<directory>` in a
    /// text is its directory.
    fn new(entries: &[(&str, &str)]) -> Self {
        let cache = RealEnvironment.cache_dir();
        let cache = cache.unwrap_or_else(|| PathBuf::from("/nonexistent"));
        // The temporary directory of the workspace's target directory.
        let directory = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("cycle-{:016x}", RealRandom::new().next_u64()));
        RealFileSystem.create_dir_all(&directory).unwrap();
        let start = Timestamp::from_unix_nanos(START);
        let machine = Self {
            files: RealFileSystem,
            environment: SimEnvironment::new([("PATH", "/usr/bin")], None)
                .with_cache_dir(directory.join("cache")),
            keychain: SimKeychain::new(),
            clock: Arc::new(SimClock::new(7, start, ClockFaults::default())),
            random: SimRandom::new(7),
            parser: RealSqlParser::new(),
            database: RealDatabase::new(&cache),
            directory,
            env: "prod",
            python: None,
            cancel: CancelToken::new(),
            interrupted: false,
            limits: Limits::default(),
            without: BTreeSet::new(),
            accepted: BTreeSet::new(),
            runs: 0,
            story: RefCell::default(),
        };
        for (path, text) in entries {
            machine.write(path, text);
        }
        machine
    }

    /// Whether its DuckDB has DuckLake, which raw needs. In CI it must.
    fn has_ducklake(&self) -> bool {
        let mut session = self.database.connect(&DatabaseLocation::InMemory).unwrap();
        let ci = RealEnvironment.var("CI").is_some();
        match session.load_extension(Extension::DuckLake) {
            Err(PortError::ExtensionUnavailable { .. }) if !ci => false,
            loaded => {
                loaded.unwrap();
                true
            }
        }
    }

    /// The root of its project.
    fn root(&self) -> PathBuf {
        self.directory.join("shop")
    }

    /// The folder of the work of its project.
    fn work(&self) -> PathBuf {
        let every = read_configuration(&self.files, &self.root()).unwrap();
        self.ports().work(&self.root(), &every).unwrap()
    }

    /// Writes `text` to the file `path` of the project.
    fn write(&self, path: &str, text: &str) {
        let path = self.root().join(path);
        let directory = self.directory.display().to_string().replace('\\', "/");
        let text = text.replace("<directory>", &directory);
        self.files.create_dir_all(path.parent().unwrap()).unwrap();
        self.files.write(&path, text.as_bytes()).unwrap();
    }

    fn python(&self) -> Option<&dyn Python> {
        self.python.as_ref().map(|python| python as _)
    }

    fn ports(&self) -> CyclePorts<'_> {
        CyclePorts {
            files: &self.files,
            environment: &self.environment,
            keychain: &self.keychain,
            clock: self.clock.as_ref(),
            adapter_clock: Arc::clone(&self.clock) as _,
            random: &self.random,
            sql_parser: &self.parser,
            database: Some(&self.database),
            witness: None,
            env: self.env,
            writer: None,
        }
    }

    /// The project, as the environment sees it.
    fn view(&self) -> Result<ProjectView, Stop> {
        let ports = ReadPorts {
            files: &self.files,
            parser: &self.parser,
            python: self.python(),
            database: Some(&self.database),
        };
        let read = read_project(&ports, &self.root())?;
        let view = ProjectView::of(&self.ports(), read);
        Ok(view.map_err(CycleError::from)?)
    }

    /// Writes down `given`, what the stage `name` gave.
    fn tell(&self, name: &str, given: &Result<String, Stop>) {
        let mut story = self.story.borrow_mut();
        match given {
            Ok(given) => writeln!(story, "$ {name}\n{given}"),
            Err(Stop::Refused(found)) => {
                writeln!(story, "$ {name}\nrefused:\n{}", lines(found))
            }
            Err(Stop::Failed(error)) => {
                let (code, hint) = (error.code(), error.hint());
                writeln!(story, "$ {name}\nfailed {code}: {error}\n  hint {hint:?}")
            }
            Err(stop) => writeln!(story, "$ {name}\n{stop:?}"),
        }
        .unwrap();
    }

    /// What `words` select, without what `exclude` does.
    fn select(&self, words: &[&str], exclude: Option<&str>) {
        let given = self
            .view()
            .and_then(|view| selected(&self.ports(), &view, words, exclude));
        self.tell(
            &format!("words {words:?} without {exclude:?}"),
            &shown(given),
        );
    }

    /// The plan of a run of `words`.
    fn plan(&self, words: &[&str]) {
        let given = self.view().and_then(|view| {
            let ports = self.ports();
            let asked = Asked::of(&ports, &view, words, None)?;
            let planned = plan_run(&ports, &view, asked)?;
            Ok(format!(
                "{}joined {:?}\nextracted first {:?}\n{}",
                steps(&planned.plan),
                planned.joined,
                planned.extracted_first,
                lines(&planned.missed),
            ))
        });
        self.tell(&format!("plan {words:?}"), &given);
    }

    /// The check after a save.
    fn check(&self) {
        let given = self.view().and_then(|view| {
            let ports = self.ports();
            let asked = Asked::of(&ports, &view, &[], None)?;
            check_run(&ports, &view, asked.request)
        });
        self.tell("check", &shown(given));
    }

    /// The rows of a step.
    fn preview(&self, asked: &StepRequest<'_>) {
        let given = self.view().and_then(|view| {
            let run = ("preview", &self.cancel);
            preview_step(&self.ports(), &view, self.python(), run, asked)
        });
        self.tell(&format!("{asked:?}"), &shown(given));
    }

    /// Runs what `words` select: stages 1 to 5.
    fn run(&mut self, words: &[&str]) {
        self.runs += 1;
        let run_id = format!("{:032x}", self.runs);
        let given = self.ran(words, &run_id);
        self.tell(&format!("run {words:?}"), &given);
    }

    // size: one run of stages 1 to 5, whose length is the literals of its stage
    fn ran(&self, words: &[&str], run_id: &str) -> Result<String, Stop> {
        let view = self.view()?;
        let ports = self.ports();
        let mut asked = Asked::of(&ports, &view, words, None)?;
        // The steps start and end in one order.
        asked.request.max_parallel = NonZeroU32::MIN;
        let reuse = reused(&ports, &view)?;
        let work = self.work();
        let run = Run::begin_with_limits(
            &self.files,
            &work,
            run_id,
            self.cancel.clone(),
            self.limits,
            self.clock.as_ref(),
        )?;
        let stores = stores(&ports, &view)?;
        let target = publication_target(&self.files, &view.read, stores).unwrap();
        let context = WorkContext {
            ports,
            database: &self.database,
            python: self.python(),
            scratch: run.scratch().to_path_buf(),
            work: work.clone(),
        };
        let stage = Stage {
            context: &context,
            cycle: &run,
            read: &view.read,
            every: &view.every,
            asked: &asked.models,
            reuse: reuse.as_ref(),
            target: target.as_ref(),
            accepted: &self.accepted,
        };
        let mut told = Told(String::new(), self.interrupted.then(|| self.cancel.clone()));
        let mut loading = Loading::whole(&|_| false, &|_| None);
        let every = view.read.models.iter().map(|model| &model.options.name);
        loading.read = Some(raw_inputs(&view.read, every));
        loading.wanted = asked.raw.clone();
        loading.needed = raw_inputs(&view.read, &asked.request.selected);
        loading.without.clone_from(&self.without);
        let ran = run_stages(&stage, &asked.request, &loading, &mut told);
        self.story.borrow_mut().push_str(&told.0);
        let ran = ran?;
        let withheld = reuse
            .as_ref()
            .zip(ran.plan.as_ref())
            .map(|(it, plan): (&Reuse<'_>, _)| it.withheld(self.env, plan));
        let said = format!(
            "{}{}named {:?}\nwithheld {withheld:?}\n",
            ran.plan.as_ref().map(steps).unwrap_or_default(),
            lines(&ran.diagnostics),
            ran.named,
        );
        if !ran.accepted.is_empty() {
            self.tell("accepted", &Ok(format!("{:?}", ran.accepted)));
        }
        for (model, older) in &ran.older {
            let older = older
                .iter()
                .map(|it| format!("{} {}", it.table, it.loaded_at));
            let older: Vec<String> = older.collect();
            self.tell(&format!("older {model}"), &Ok(older.join(", ")));
        }
        Ok(format!("{said}{:#?}", run.finish(ran.outcome)))
    }

    /// Runs `statements` on the DuckDB file `name` of its directory.
    fn on_file(&self, name: &str, statements: &[&str]) {
        let file = DatabaseLocation::File(self.directory.join(name));
        let mut session = self.database.connect(&file).unwrap();
        for statement in statements {
            session
                .execute(&SqlText::external(*statement), &[])
                .unwrap();
        }
    }

    /// Changes one byte in the middle of the kept result of each model it computed so far.
    fn damage_results(&self) {
        let candidates = self.work().join("candidates");
        for candidate in self.files.list_dir(&candidates).unwrap() {
            let result = candidate.join("result.arrow");
            let mut bytes = self.files.read(&result).unwrap();
            let middle = bytes.len() / 2;
            bytes[middle] ^= 0xff;
            self.files.write(&result, &bytes).unwrap();
        }
    }

    /// All that happened, with a name in place of its real directory, of its version and of
    /// each hash.
    fn story(&self) -> String {
        let work = self.work().display().to_string().replace('\\', "/");
        let story = self.story.borrow().replace("\\\\", "/");
        let story = story.replace(&work, "<work>");
        let directory = self.directory.display().to_string().replace('\\', "/");
        let story = story
            .replace(&directory, "<directory>")
            .replace(env!("CARGO_PKG_VERSION"), "<version>");
        named_hashes(&story)
    }
}

impl Drop for Machine {
    /// A failing test leaves its files to look at.
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = RealFileSystem.remove_dir_all(&self.directory);
        }
    }
}

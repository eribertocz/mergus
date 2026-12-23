//! A cycle on a project, from what a command asks of it to its results (MG-REQ-0701): a machine
//! whose stages are called one after the other, and all that each one gives, compared whole with
//! a snapshot.

mod computed;
mod planned;
mod shared;
mod shown;

use std::cell::RefCell;
use std::fmt::{Debug, Write as _};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mergus_contracts::Diagnostic;
use mergus_contracts::generated::mergus_plan_v1::Step;
use mergus_cycle::{
    Asked, CycleError, CyclePorts, Limits, ProjectView, ReadPorts, Reuse, Rows, Run, RunProgress,
    Stage, StepEnd, StepEvents, StepRequest, Stop, WorkContext, check_run, plan_run, preview_step,
    read_project, reused, run_parameters, run_stages, selected,
};
use mergus_plan::{GateReport, Plan};
use mergus_ports::real::{
    RealDatabase, RealEnvironment, RealFileSystem, RealRandom, RealSqlParser,
};
use mergus_ports::{
    CancelToken, Database as _, DatabaseLocation, Environment as _, Extension, FileSystem,
    PortError, Random as _, Timestamp,
};
use mergus_project::ReadProject;
use mergus_publish::ResultRecord;
use mergus_sim::{ClockFaults, SimClock, SimEnvironment, SimKeychain, SimRandom};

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
    /// Set before a run to cancel it.
    cancel: CancelToken,
    limits: Limits,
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
            cancel: CancelToken::new(),
            limits: Limits::default(),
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

    /// Writes `text` to the file `path` of the project.
    fn write(&self, path: &str, text: &str) {
        let path = self.root().join(path);
        let directory = self.directory.display().to_string().replace('\\', "/");
        let text = text.replace("<directory>", &directory);
        self.files.create_dir_all(path.parent().unwrap()).unwrap();
        self.files.write(&path, text.as_bytes()).unwrap();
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
        }
    }

    /// The project, as the environment sees it.
    fn view(&self) -> Result<ProjectView, Stop> {
        let ports = ReadPorts {
            files: &self.files,
            parser: &self.parser,
            python: None,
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
            preview_step(&self.ports(), &view, None, run, asked)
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

    fn ran(&self, words: &[&str], run_id: &str) -> Result<String, Stop> {
        let view = self.view()?;
        let ports = self.ports();
        let mut asked = Asked::of(&ports, &view, words, None)?;
        // The steps start and end in one order.
        asked.request.max_parallel = NonZeroU32::MIN;
        let reuse = reused(&ports, &view)?;
        let run = Run::begin_with_limits(
            &self.files,
            &view.read.root,
            run_id,
            self.cancel.clone(),
            self.limits,
            self.clock.as_ref(),
        )?;
        let context = WorkContext {
            ports,
            database: &self.database,
            python: None,
            scratch: run.scratch().to_path_buf(),
            parameters: run_parameters(&asked.request),
        };
        let stage = Stage {
            context: &context,
            cycle: &run,
            read: &view.read,
            asked: &asked.models,
            reuse: reuse.as_ref(),
            target: None,
        };
        let mut told = Told(String::new());
        let ran = run_stages(&stage, &asked.request, &mut told);
        self.story.borrow_mut().push_str(&told.0);
        let ran = ran?;
        let withheld = reuse
            .as_ref()
            .map(|it: &Reuse<'_>| it.withheld(self.env, &ran.plan));
        let said = format!(
            "{}{}named {:?}\nwithheld {withheld:?}\n",
            steps(&ran.plan),
            lines(&ran.warnings),
            ran.named,
        );
        Ok(format!("{said}{:#?}", run.finish(ran.outcome)))
    }

    /// All that happened, with a name in place of its real directory, of its version and of
    /// each hash.
    fn story(&self) -> String {
        let story = self.story.borrow().replace("\\\\", "/");
        let directory = self.directory.display().to_string().replace('\\', "/");
        let story = story
            .replace(&directory, "<directory>")
            .replace(env!("CARGO_PKG_VERSION"), "<version>");
        named_hashes(&story)
    }
}

/// What a run says.
struct Told(String);

impl StepEvents for Told {
    fn started(&mut self, step: &Step) {
        writeln!(self.0, "started {}", step.model).unwrap();
    }

    fn finished(&mut self, step: &Step, end: &StepEnd) {
        writeln!(self.0, "finished {} {}", step.model, end.succeeded).unwrap();
    }

    fn tested(&mut self, record: &ResultRecord) {
        writeln!(self.0, "tested {record:?}").unwrap();
    }
}

impl RunProgress for Told {
    fn planned(&mut self, plan: &Plan, _: &ReadProject) {
        write!(self.0, "planned\n{}", steps(plan)).unwrap();
    }

    fn gated(&mut self, gates: &GateReport) {
        writeln!(self.0, "gated {}", gates.results().len()).unwrap();
    }

    fn executing(&mut self, plan: &Plan) -> Result<(), CycleError> {
        writeln!(self.0, "executing {}", plan.document().steps.len()).unwrap();
        Ok(())
    }

    fn executed(&mut self) -> Result<(), CycleError> {
        self.0.push_str("executed\n");
        Ok(())
    }

    fn loaded(&mut self, loads: &Rows) -> Result<(), CycleError> {
        writeln!(self.0, "loaded {loads:?}").unwrap();
        Ok(())
    }

    fn read(&mut self, lineage: &Rows) -> Result<(), CycleError> {
        for row in lineage {
            writeln!(self.0, "read {row:?}").unwrap();
        }
        Ok(())
    }

    fn note(&mut self, line: &str) -> Result<(), CycleError> {
        writeln!(self.0, "note {line}").unwrap();
        Ok(())
    }
}

/// `given`, written.
fn shown<T: Debug>(given: Result<T, Stop>) -> Result<String, Stop> {
    given.map(|given| format!("{given:#?}"))
}

/// Each of `found`, on a line.
fn lines(found: &[Diagnostic]) -> String {
    found.iter().map(|it| format!("{it:?}\n")).collect()
}

/// The steps of `plan`, each on a line.
fn steps(plan: &Plan) -> String {
    let steps = plan.document().steps.iter();
    steps.map(|it| format!("  {it:?}\n")).collect()
}

/// `text` with each hash, 64 hexadecimal digits, named by its order.
fn named_hashes(text: &str) -> String {
    let mut names: Vec<&str> = Vec::new();
    let mut named = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(|it: char| it.is_ascii_hexdigit()) {
        let digits = &rest[start..];
        let end = digits
            .find(|it: char| !it.is_ascii_hexdigit())
            .unwrap_or(digits.len());
        named.push_str(&rest[..start]);
        let hash = &digits[..end];
        if end == 64 {
            let at = names.iter().position(|name| *name == hash);
            let at = at.unwrap_or_else(|| {
                names.push(hash);
                names.len() - 1
            });
            write!(named, "<hash {at}>").unwrap();
        } else {
            named.push_str(hash);
        }
        rest = &digits[end..];
    }
    named + rest
}

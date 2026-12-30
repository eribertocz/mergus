//! MG-REQ-0716: the sessions of a run share the memory and the processors of the machine.

use std::num::NonZeroU32;
use std::path::Path;
use std::sync::{Arc, Mutex};

use mergus_cycle::Share;
use mergus_ports::real::RealDatabase;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, FileSystem, PortError, Resources, SessionLimit,
};
use mergus_sim::{SimFileSystem, SimRandom};

use crate::tests::{PROJECT, ROOT, Setup, project};

/// The limit of each session opened, `None` for one without limit.
type Opened = Arc<Mutex<Vec<Option<SessionLimit>>>>;

/// A real DuckDB on a machine, or in a container, with `resources`.
struct Machine {
    inner: Box<dyn Database>,
    resources: Resources,
    opened: Opened,
}

impl Machine {
    fn over(&self, inner: Box<dyn Database>) -> Option<Box<dyn Database>> {
        Some(Box::new(Self {
            inner,
            resources: self.resources,
            opened: Arc::clone(&self.opened),
        }))
    }
}

impl Database for Machine {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        self.opened.lock().unwrap().push(self.inner.session_limit());
        self.inner.connect(location)
    }

    fn resources(&self) -> Result<Option<Resources>, PortError> {
        Ok(Some(self.resources))
    }

    fn limited_to(&self, limit: SessionLimit) -> Option<Box<dyn Database>> {
        self.over(self.inner.limited_to(limit)?)
    }

    fn session_limit(&self) -> Option<SessionLimit> {
        self.inner.session_limit()
    }
}

/// The limit of each session of `mergus <args>` on `files`, in order, on a machine with
/// `processors`.
fn limits(files: &SimFileSystem, args: &[&str], processors: u32) -> Vec<SessionLimit> {
    let opened = Opened::default();
    let machine = Machine {
        inner: Box::new(RealDatabase::new(Path::new("/nonexistent"))),
        resources: resources(processors),
        opened: Arc::clone(&opened),
    };
    let random = SimRandom::new(7);
    let outcome = Setup {
        files,
        cwd: ROOT,
        args,
        vars: &[],
        random: &random,
        seed: 7,
        terminal: false,
        input: None,
    }
    .run_with_database(&machine);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let opened = opened.lock().unwrap();
    opened.iter().flatten().copied().collect()
}

/// A machine of 2 GiB with `processors`.
fn resources(processors: u32) -> Resources {
    Resources {
        memory: 2 << 30,
        processors: NonZeroU32::new(processors).unwrap(),
    }
}

/// The share of each of `models` at once on a machine with `processors`.
fn share(processors: u32, models: u32) -> SessionLimit {
    Share::of(resources(processors), NonZeroU32::new(models).unwrap()).session
}

/// A project of the models `models`: the name and the SQL of each.
fn of(models: &[(&str, &str)]) -> SimFileSystem {
    let texts: Vec<(String, &str)> = models
        .iter()
        .map(|(name, sql)| (format!("code/models/{name}.sql"), *sql))
        .collect();
    let mut entries = vec![("code/project.toml", PROJECT)];
    entries.extend(texts.iter().map(|(path, sql)| (path.as_str(), *sql)));
    project(&entries)
}

const ONE: &str = "SELECT 1 AS id";

#[test]
fn mg_req_0716_parallelism_respects_budget() {
    for (max_parallel, processors, models) in [("1", 8, 1), ("3", 8, 3), ("4", 8, 4), ("4", 2, 2)] {
        let args = ["run", "--max-parallel", max_parallel];
        let files = of(&[
            ("a", ONE),
            ("b", "SELECT 2 AS id"),
            ("c", "SELECT 3 AS id"),
            ("d", "SELECT 4 AS id"),
        ]);
        let limits = limits(&files, &args, processors);
        // What runs beside no model has the whole of the share; each model, its part.
        let one = share(processors, models);
        let whole = share(processors, 1);
        assert!(limits.iter().all(|limit| *limit == one || *limit == whole));
        let of_models = limits.iter().filter(|limit| **limit == one).count();
        assert!(of_models >= 4, "{limits:?}");
        let used = one.memory * u64::from(models);
        assert!(used <= resources(processors).memory / 10 * 7);
        assert!(one.threads.get() * models <= processors);
    }
}

/// Stage 5 tests the result of each model beside the other models: in a session of its part.
#[test]
fn mg_req_0716_the_tests_of_a_model_share_as_the_model() {
    let of_models = |options: &str| {
        let files = of(&[("a", ONE), ("b", "SELECT 2 AS id")]);
        let path = Path::new(ROOT).join("code/models/mergus.toml");
        files.write(&path, options.as_bytes()).unwrap();
        let limits = limits(&files, &["run", "--max-parallel", "2"], 8);
        let one = share(8, 2);
        limits.iter().filter(|limit| **limit == one).count()
    };
    let check = "checks = { not_null = [\"id\"] }\n";
    let checks = ["[a]\n", check, "[b]\n", check].concat();
    assert_eq!(of_models(&checks), of_models("") + 2);
}

#[test]
fn mg_req_0716_a_model_alone_gets_the_whole_share() {
    let alone = of(&[("a", ONE)]);
    let chain = of(&[
        ("a", ONE),
        ("b", "SELECT id FROM a"),
        ("c", "SELECT id FROM b"),
    ]);
    for (files, models) in [(alone, 1), (chain, 3)] {
        let limits = limits(&files, &["run"], 8);
        assert!(limits.len() >= models, "{limits:?}");
        assert!(
            limits.iter().all(|limit| *limit == share(8, 1)),
            "{limits:?}"
        );
        assert_eq!(limits[0].threads.get(), 8);
    }
}

#[test]
fn mg_req_0716_a_preview_shares_as_a_run() {
    let files = of(&[("a", ONE), ("b", "SELECT id FROM a")]);
    let limits = limits(&files, &["preview", "b"], 8);
    assert!(limits.len() >= 2, "{limits:?}");
    assert!(
        limits.iter().all(|limit| *limit == share(8, 1)),
        "{limits:?}"
    );
}

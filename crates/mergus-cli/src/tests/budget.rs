//! MG-REQ-0716: the sessions of a run share the memory and the processors of the machine.

use std::num::NonZeroU32;
use std::path::Path;
use std::sync::{Arc, Mutex};

use mergus_ports::real::RealDatabase;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, PortError, Resources, SessionLimit,
};
use mergus_sim::SimRandom;

use super::run::orders;
use super::{ROOT, Setup};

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

#[test]
fn mg_req_0716_parallelism_respects_budget() {
    let number = |number| NonZeroU32::new(number).unwrap();
    for (max_parallel, processors, threads) in [("1", 8, 8), ("4", 8, 2), ("4", 2, 1)] {
        let resources = Resources {
            memory: 2 << 30,
            processors: number(processors),
        };
        let opened = Opened::default();
        let machine = Machine {
            inner: Box::new(RealDatabase::new(Path::new("/nonexistent"))),
            resources,
            opened: Arc::clone(&opened),
        };
        let random = SimRandom::new(7);
        let files = orders();
        let outcome = Setup {
            files: &files,
            cwd: ROOT,
            args: &["run", "--max-parallel", max_parallel],
            vars: &[],
            random: &random,
            seed: 7,
            terminal: false,
            input: None,
        }
        .run_with_database(&machine);
        assert_eq!(outcome.exit, 0, "{outcome:?}");
        let models = max_parallel.parse::<u32>().unwrap().min(processors);
        let limits: Vec<SessionLimit> = opened.lock().unwrap().iter().flatten().copied().collect();
        // The three models of the project, each in a session of its own at least.
        assert!(limits.len() >= 3, "{limits:?}");
        for limit in limits {
            let used = limit.memory * u64::from(models);
            assert!(used <= resources.memory / 10 * 7, "{limit:?}");
            assert_eq!(limit.threads, number(threads));
        }
    }
}

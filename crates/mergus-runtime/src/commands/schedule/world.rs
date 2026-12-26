//! What the scheduler of the binary reads: the project, read again at every tick, its ops
//! tables, its sources, its gold and the runs of the project (MG-REQ-0731 to MG-REQ-0734).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use mergus_adapter_ducklake::{Zone, zone_storage};
use mergus_catalog::{CatalogStore, Lease};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_cycle::{ReadPorts, read_project, seen};
use mergus_load::{ListedFile, SourceCheck};
use mergus_ops::alerts::{AlertKind, Findings, Incident, Resolved};
use mergus_ops::{OpsSettings, freshness_facts};
use mergus_ports::{ParseOnce, Python, ReadOnce, Timestamp};
use mergus_project::{Configuration, ReadProject, Schedule, read_configuration};
use mergus_publish::{
    FreshTable, Judged, Lineage, Taker, current_manifest, fresh_tables, judge, live_for_reader,
    scratch_dir,
};
use mergus_schedule::{ScheduleWorld, ScheduledTable};

use crate::commands::ops::alerts::Alerts;
use crate::commands::ports::Ports;

/// The project as one turn of the scheduler reads it, once for every check of the turn
/// (MG-REQ-1355.1).
pub(crate) struct Turn<'p> {
    files: &'p ReadOnce<'p>,
    parser: &'p ParseOnce<'p>,
    read: RefCell<Option<Rc<Seen>>>,
}

/// Stage 1 of the project, seen by its environment, and the configuration of every
/// environment.
type Seen = (ReadProject, Configuration);

impl<'p> Turn<'p> {
    /// A turn that reads the project through `files` and `parser`.
    pub(crate) fn new(files: &'p ReadOnce<'p>, parser: &'p ParseOnce<'p>) -> Self {
        Self {
            files,
            parser,
            read: RefCell::default(),
        }
    }

    /// Forgets the project: the next turn reads it again.
    fn begin(&self) {
        self.files.forget();
        self.parser.forget();
        self.read.take();
    }
}

/// The world of the scheduler of the environment of `ports`, for the project at `root`.
pub(crate) struct World<'p, 'a> {
    pub(crate) ports: &'p Ports<'a>,
    pub(crate) turn: Turn<'p>,
    pub(crate) root: PathBuf,
    /// The Python of the project's `.py` models, located once; `None` reads none.
    pub(crate) python: Option<Box<dyn Python>>,
    /// This machine.
    pub(crate) host: String,
    /// The `run_id` of the scheduler's own invocation.
    pub(crate) run_id: String,
}

impl World<'_, '_> {
    /// The configuration of the project and the one its environment sees.
    fn configuration(&self) -> Result<(Configuration, Configuration), String> {
        let every =
            read_configuration(self.ports.files, &self.root).map_err(|error| error.to_string())?;
        let seen =
            seen(&self.ports.cycle(), &self.root, &every).map_err(|error| error.to_string())?;
        Ok((every, seen))
    }

    fn settings(&self, every: &Configuration) -> OpsSettings {
        OpsSettings::of_project(&self.root, Some(&every.project.value))
    }

    /// The current manifest of the environment; `None` when it never published.
    fn manifest(&self, seen: &Configuration) -> Option<MergusManifest> {
        current_manifest(self.ports.files, &self.root, seen, self.ports.env)
            .ok()
            .flatten()
    }

    /// The catalog of the gold of the environment; `None` without a `[gold]`.
    fn gold(&self, seen: &Configuration) -> Option<CatalogStore<'_>> {
        zone_storage(seen)
            .into_iter()
            .find(|storage| storage.zone == Zone::Gold)
            .map(|gold| mergus_publish::gold_catalog(self.ports.files, &self.root, &gold.location))
    }

    /// The project as this turn reads it.
    fn read(&self) -> Result<Rc<Seen>, String> {
        if let Some(read) = &*self.turn.read.borrow() {
            return Ok(Rc::clone(read));
        }
        let read_ports = ReadPorts {
            files: self.ports.files,
            parser: self.ports.sql_parser,
            python: self.python.as_deref(),
            database: self.ports.database,
        };
        let mut read = read_project(&read_ports, &self.root).map_err(|error| error.to_string())?;
        let (every, seen) = self.configuration()?;
        read.configuration = seen;
        let read = Rc::new((read, every));
        self.turn.read.replace(Some(Rc::clone(&read)));
        Ok(read)
    }

    fn reader(&self) -> Taker {
        Taker {
            run_id: String::new(),
            command: "schedule".to_owned(),
            host: self.host.clone(),
            project: self.root.clone(),
            pid: self.ports.spawner.own_id(),
        }
    }
}

/// The run lock of the run `run_id` of the project at `root` (MG-REQ-0503.3).
fn run_lock(root: &Path, run_id: &str) -> PathBuf {
    scratch_dir(root, run_id).with_extension("lock")
}

impl ScheduleWorld for World<'_, '_> {
    fn schedule(&self) -> Result<Schedule, String> {
        // The first thing a turn reads: it takes the project as it is now.
        self.turn.begin();
        self.configuration().map(|(every, _)| every.schedule())
    }

    fn freshness(&self, now: Timestamp) -> Result<Vec<(FreshTable, Judged)>, String> {
        let project = self.read()?;
        let (read, every) = &*project;
        let tables = fresh_tables(read);
        if tables.is_empty() {
            return Ok(Vec::new());
        }
        let database = self
            .ports
            .ops_waiting()
            .ok_or_else(|| "no database opens `ops.duckdb`".to_owned())?;
        let facts = freshness_facts(
            &database,
            self.ports.files,
            &self.settings(every),
            self.ports.env,
        )
        .map_err(|error| error.to_string())?;
        Ok(tables
            .into_iter()
            .map(|table| {
                let judged = judge(&table, &facts, now);
                (table, judged)
            })
            .collect())
    }

    fn record_breaches(
        &self,
        breached: &[&FreshTable],
        fresh: &[&FreshTable],
    ) -> Result<(), String> {
        let (every, seen) = self.configuration()?;
        // MG-REQ-0732.1: an environment that never published has no breach.
        let Some(manifest) = self.manifest(&seen) else {
            return Ok(());
        };
        let findings = breach_findings(&manifest, breached, fresh);
        if findings.opened.is_empty() && findings.resolved.is_empty() {
            return Ok(());
        }
        let alerts = Alerts::of_project(self.ports, Some(&every.project.value));
        alerts
            .record(
                self.ports,
                &self.settings(&every),
                &manifest.run_id,
                findings,
            )
            .map(drop)
    }

    fn record_brake(&self, run_id: Option<&str>) -> Result<(), String> {
        let (every, _) = self.configuration()?;
        let Some(brake) =
            Incident::coded(AlertKind::EmergencyBrake, self.ports.env, Vec::new(), None)
        else {
            return Ok(());
        };
        let findings = Findings {
            opened: vec![brake],
            resolved: Vec::new(),
            duration_ms: None,
        };
        let alerts = Alerts::of_project(self.ports, Some(&every.project.value));
        // MG-REQ-0737.2 (#816): the last scheduled run's; a brake tripped by crashed runs whose
        // `run_id` was never seen carries the scheduler's own.
        let run_id = run_id.unwrap_or(&self.run_id);
        alerts
            .record(self.ports, &self.settings(&every), run_id, findings)
            .map(drop)
    }

    fn check_source(&self, source: &str, previous: &[ListedFile]) -> SourceCheck {
        match self.configuration() {
            Ok((_, seen)) => super::sources::check(self.ports, &self.root, &seen, source, previous),
            Err(message) => SourceCheck::Failed(message),
        }
    }

    fn live_lease(&self, now: Timestamp) -> Option<Lease> {
        let (_, seen) = self.configuration().ok()?;
        let catalog = self.gold(&seen)?;
        let found = catalog.read_lease(self.ports.clock, self.ports.env).ok()?;
        live_for_reader(self.ports.files, &self.reader(), &found, now)
    }

    fn gold_tables(&self) -> Result<Vec<ScheduledTable>, String> {
        let project = self.read()?;
        let (read, _) = &*project;
        let lineage = Lineage::new(read);
        Ok(read
            .layout
            .models
            .iter()
            .filter(|model| model.published_name().is_some())
            .map(|model| ScheduledTable {
                model: model.name.clone(),
                sources: lineage
                    .raw(&model.name)
                    .iter()
                    .map(|(source, _)| source.clone())
                    .collect(),
            })
            .collect())
    }

    fn run_alive(&self, run_id: &str) -> bool {
        matches!(
            self.ports
                .files
                .lock_existing(&run_lock(&self.root, run_id)),
            Ok(None)
        )
    }
}

/// The incidents of `breached` and the resolutions of `fresh` (MG-REQ-0732, MG-REQ-1125.1):
/// a `freshness_breach` rooted at the table, affecting it and its downstream tables in the
/// current manifest `manifest`.
pub(crate) fn breach_findings(
    manifest: &MergusManifest,
    breached: &[&FreshTable],
    fresh: &[&FreshTable],
) -> Findings {
    let published: std::collections::BTreeSet<&str> = manifest
        .tables
        .iter()
        .map(|table| table.name.as_str())
        .collect();
    let opened = breached
        .iter()
        .filter(|table| published.contains(table.table.as_str()))
        .filter_map(|table| {
            let affected = std::iter::once(table.table.clone())
                .chain(
                    table
                        .downstream()
                        .into_iter()
                        .filter(|name| published.contains(name.as_str())),
                )
                .collect();
            Incident::coded(
                AlertKind::FreshnessBreach,
                &table.table,
                affected,
                table.owner.clone(),
            )
        })
        .collect();
    let resolved = fresh
        .iter()
        .map(|table| Resolved {
            kind: AlertKind::FreshnessBreach,
            model: Some(table.table.clone()),
        })
        .collect();
    Findings {
        opened,
        resolved,
        duration_ms: None,
    }
}

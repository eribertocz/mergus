//! A gold world shared by its runs: the simulated file system that holds the catalog, the
//! lake (real gold, MG-REQ-0128) and the clock; the publication of one run; and what the pointer shows a reader.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use mergus_adapter::{VersionRef, WriteMode};
use mergus_catalog::{CatalogStore, DocumentId, ManifestId};
use mergus_contracts::generated::mergus_manifest_v1::{
    Freshness, Health, HealthStatus, MergusManifest, Pin, PinKind, Quality, QualityStatus, Table,
    TableLevel,
};
use mergus_contracts::{Text, validate_manifest};
use mergus_plan::StepFailure;
use mergus_ports::{CancelToken, Clock, FileSystem, Random, Timestamp};
use mergus_publish::{
    Documents, Ending, GoldTable, Integrity, Previous, PublicationChecks, PublicationStep,
    PublicationStore, PublishError, Published, Stage6, Verified, finish_left, publish,
};
use mergus_quality::Gate;
use mergus_sim::{ClockFaults, SimClock, SimCrash, SimFileSystem, SimRandom, Violation};

use crate::scenarios::lake::{Lake, stream};

/// The folder of the published documents of the project at `/project` (MG-REQ-0538.4).
pub const GOLD: &str = "/project/mergus/published";
/// The environment every run publishes.
pub const ENVIRONMENT: &str = "prod";
/// The levels a table can be drawn at.
pub const LEVELS: [TableLevel; 6] = [
    TableLevel::A,
    TableLevel::AExt,
    TableLevel::B,
    TableLevel::C,
    TableLevel::CPlus,
    TableLevel::F,
];
/// 2026-11-29T12:00:00Z.
const START: i128 = 1_795_953_600_000_000_000;

/// What a run does to one table: writes these rows in this mode, or keeps it.
pub type Write = Option<(WriteMode, Vec<i64>)>;

/// The shared state of a world.
pub struct World {
    pub files: Arc<SimFileSystem>,
    pub lake: Lake,
    pub clock: Arc<SimClock>,
    /// The level of each gold table, by model name.
    pub levels: BTreeMap<String, TableLevel>,
    /// The witness of the secret values the next run read, if any (MG-REQ-0145).
    pub witness: Option<mergus_security::Witness>,
}

/// Checks that the chain of manifests of `catalog` that ends at `head` breaks nowhere.
pub fn whole_chain(catalog: &CatalogStore<'_>, head: &ManifestId) -> Result<(), String> {
    let chain = mergus_publish::chain_from(catalog, Some(head.clone()));
    let chain = chain.map_err(|error| error.to_string())?;
    match chain.broken.first() {
        Some(broken) => Err(broken.reason.to_string()),
        None => Ok(()),
    }
}

impl World {
    /// A world of `levels.len()` tables `t0`, `t1`… at `levels`.
    pub fn new(levels: &[TableLevel]) -> Self {
        let names: Vec<String> = (0..levels.len()).map(|index| format!("t{index}")).collect();
        Self::named(&names, levels)
    }

    /// A world of the tables `names` at `levels`.
    pub fn named(names: &[String], levels: &[TableLevel]) -> Self {
        Self::timed(names, levels, 1, ClockFaults::default())
    }

    /// A world of the tables `names` at `levels`, whose clock meets `faults` drawn from
    /// `seed`.
    pub fn timed(names: &[String], levels: &[TableLevel], seed: u64, faults: ClockFaults) -> Self {
        let clock = Arc::new(SimClock::new(
            seed,
            Timestamp::from_unix_nanos(START),
            faults,
        ));
        Self {
            files: Arc::new(SimFileSystem::new()),
            lake: Lake::new(Arc::clone(&clock) as Arc<dyn mergus_ports::Clock>),
            clock,
            levels: names.iter().cloned().zip(levels.iter().copied()).collect(),
            witness: None,
        }
    }

    /// After a run: when its process died, what the file system holds is what was on the
    /// disk, a torn last write drawn from `seed` included (MG-REQ-0118). The next run comes
    /// an hour later, as scheduled runs do.
    pub fn restart(&self, crash: &SimCrash, seed: u64) {
        if crash.crashed() {
            self.files.crash(seed);
        }
        self.clock.advance(Duration::from_secs(3_600));
    }

    /// Writes `contents` at `path` and syncs it, as a file of the project saved before the
    /// runs: it is on the disk.
    pub fn save(&self, path: &Path, contents: &[u8]) -> Result<(), mergus_ports::PortError> {
        self.files.write(path, contents)?;
        self.files.sync_file(path)
    }

    /// The simulated time the world spent.
    pub fn simulated(&self) -> Duration {
        self.clock.monotonic().elapsed()
    }

    /// Levels for `count` tables drawn from `random`.
    pub fn draw_levels(random: &dyn Random, count: usize) -> Vec<TableLevel> {
        (0..count)
            .map(|_| LEVELS[usize::try_from(random.next_u64() % 6).unwrap()])
            .collect()
    }

    /// Publishes `writes`, one per table, through `files` and `gold`, drawing the manifest
    /// identifier from `manifest_seed`.
    pub fn publish(
        &self,
        files: &dyn FileSystem,
        gold: &mut dyn PublicationStore,
        manifest_seed: u64,
        writes: &[Write],
        checks: &mut Checks,
    ) -> Result<Published, PublishError> {
        self.publish_to(&catalog(files), gold, manifest_seed, writes, checks)
    }

    /// Publishes `writes`, as [`World::publish`] does, into `catalog`.
    pub fn publish_to(
        &self,
        catalog: &CatalogStore<'_>,
        gold: &mut dyn PublicationStore,
        manifest_seed: u64,
        writes: &[Write],
        checks: &mut Checks,
    ) -> Result<Published, PublishError> {
        let random = SimRandom::new(manifest_seed);
        // Each run has an identifier of its own.
        let run_id = format!("{manifest_seed:032x}");
        let previous = Previous::read(catalog, ENVIRONMENT)?;
        let stage = Stage6 {
            catalog,
            environment: ENVIRONMENT,
            levels: &self.levels,
            run_id: &run_id,
            mergus_version: "0.5.0",
            rollback_window: Duration::from_secs(7 * 86_400),
            clock: &*self.clock,
            random: &random,
            strict_integrity: false,
            lineage: &BTreeMap::new(),
            names: true,
            location: GOLD,
            previous: previous.as_ref(),
            cancel: &CancelToken::new(),
            witness: self.witness.as_ref(),
            copied: std::collections::BTreeSet::new(),
            data_paths: std::collections::BTreeMap::new(),
            reused: std::collections::BTreeSet::new(),
            base_manifest_id: None,
            source_commit: None,
            lease: None,
            replaces_others: true,
            breaches: Box::leak(Box::default()),
            older: Box::leak(Box::default()),
        };
        let tables = self
            .levels
            .keys()
            .zip(writes)
            .map(|(name, write)| GoldTable {
                model: name.clone(),
                entry: entry(name),
                write: write
                    .clone()
                    .map(|(mode, rows)| (mode, stream(rows).into())),
            })
            .collect::<Vec<_>>();
        publish(&stage, gold, tables, checks)
            .map(|published| published.expect("the publication was not cancelled"))
    }

    /// Ends the publication that a stopped run left between its commit and its pointer, as the
    /// next command does before anything else (MG-REQ-0906.4), and returns its manifest.
    pub fn end_left(&self) -> Result<Option<ManifestId>, Violation> {
        self.end_left_in(&catalog(&*self.files))
    }

    /// Ends what [`World::end_left`] does, into `catalog`.
    pub fn end_left_in(&self, catalog: &CatalogStore<'_>) -> Result<Option<ManifestId>, Violation> {
        let ending = Ending {
            catalog,
            environment: ENVIRONMENT,
            location: GOLD,
            clock: &*self.clock,
            lease: None,
        };
        finish_left(&ending, &mut self.lake.reader())
            .map_err(|error| Violation::new(format!("what a run left cannot be ended: {error}")))
    }

    /// Checks INV-01 on what the pointer names and returns it: a manifest whose chain
    /// verifies, valid against its schema, with every table of the world, each read at a
    /// version the lake committed.
    pub fn check_pointer(&self) -> Result<Option<View>, Violation> {
        self.check_in(&catalog(&*self.files))
    }

    /// Checks INV-01 on what the pointer of `catalog` names, as [`World::check_pointer`]
    /// does.
    pub fn check_in(&self, catalog: &CatalogStore<'_>) -> Result<Option<View>, Violation> {
        let broken = |what: String| Violation::new(format!("INV-01: {what}"));
        let Some(view) = visible_in(catalog).map_err(broken)? else {
            return Ok(None);
        };
        whole_chain(catalog, &view.id).map_err(broken)?;
        validate_manifest(&view.manifest).map_err(|error| broken(error.to_string()))?;
        let names: Vec<&String> = view.manifest.tables.iter().map(|t| &t.name).collect();
        if !names.iter().copied().eq(self.levels.keys()) {
            return Err(broken(format!(
                "the manifest has only the tables {names:?}"
            )));
        }
        for table in &view.manifest.tables {
            let Some(version) = pinned(table) else {
                continue;
            };
            let held = self.lake.at(version.as_str());
            if held.is_none_or(|contents| !contents.contains_key(&table.physical)) {
                return Err(broken(format!(
                    "`{}` is pinned at version {}, which the lake never committed",
                    table.name,
                    version.as_str()
                )));
            }
        }
        Ok(Some(view))
    }
}

/// `writes`, where a table kept by a run is written with no row instead when nothing is
/// published yet: a first publication has no previous token to keep.
pub fn first(writes: &[Write], published: bool) -> Vec<Write> {
    writes
        .iter()
        .map(|write| match write {
            None if !published => Some((WriteMode::Replace, Vec::new())),
            write => write.clone(),
        })
        .collect()
}

/// The manifest the pointer names.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub id: ManifestId,
    pub manifest: MergusManifest,
}

/// What the pointer names in `files`, `None` when there is no pointer.
pub fn visible(files: &dyn FileSystem) -> Result<Option<View>, String> {
    visible_in(&catalog(files))
}

/// What the pointer of `catalog` names, `None` when there is no pointer.
pub fn visible_in(catalog: &CatalogStore<'_>) -> Result<Option<View>, String> {
    let Some(id) = catalog.latest(ENVIRONMENT).map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let bytes = catalog.read_manifest(&id).map_err(|e| e.to_string())?;
    let manifest = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    Ok(Some(View { id, manifest }))
}

/// The version `table` is pinned at, `None` when it is read live.
pub fn pinned(table: &Table) -> Option<VersionRef> {
    (table.pin.kind != PinKind::Live)
        .then(|| table.pin.snapshot_id.clone().or(table.pin.version.clone()))
        .flatten()
        .map(VersionRef::new)
}

/// The catalog under the gold location of `files`.
pub fn catalog(files: &dyn FileSystem) -> CatalogStore<'_> {
    CatalogStore::local(files, Path::new(GOLD))
}

/// The manifest entry of `name`, stored as `gold.<name>`, before stage 6 fills it.
pub fn entry(name: &str) -> Table {
    Table {
        name: name.to_owned(),
        physical: format!("gold.{name}"),
        definition: None,
        fingerprint: None,
        level: TableLevel::C,
        engine: "ducklake".to_owned(),
        location: "/gold/lake/".to_owned(),
        encrypted: false,
        data_version: None,
        data_token: None,
        row_count: None,
        live: false,
        older_inputs: None,
        freshness: Freshness {
            data_as_of: None,
            fresh: None,
        },
        pin: Pin {
            kind: PinKind::Live,
            snapshot_id: None,
            version: None,
            files: None,
            table: None,
        },
        quality: Quality {
            status: QualityStatus::Passed,
            passed: 0,
            warned: 0,
            failed: 0,
        },
        health: Health {
            status: HealthStatus::Healthy,
            reason: None,
        },
        pii: None,
    }
}

/// The steps of stage 6 the caller gives; the step `fail` fails.
#[derive(Debug, Default)]
pub struct Checks {
    pub fail: Option<PublicationStep>,
}

impl Checks {
    fn step(&self, step: PublicationStep) -> Result<(), StepFailure> {
        if self.fail == Some(step) {
            return Err(StepFailure {
                rule: None,
                name: step.to_string(),
                code: None,
                message: Text::verbatim(format!("the {step} failed")),
            });
        }
        Ok(())
    }
}

impl PublicationChecks for Checks {
    fn run_tests(&mut self) -> Result<Gate, StepFailure> {
        self.step(PublicationStep::Tests)?;
        Ok(Gate::default())
    }

    fn check_schema(&mut self) -> Result<Vec<mergus_plan::GateError>, StepFailure> {
        Ok(Vec::new())
    }

    fn describe(&mut self, version: &VersionRef) -> Result<Verified, StepFailure> {
        Ok(verified(version))
    }

    fn check_integrity(
        &mut self,
        _version: &VersionRef,
        _verified: &Verified,
    ) -> Result<Integrity, StepFailure> {
        self.step(PublicationStep::Integrity)?;
        Ok(Integrity::default())
    }

    fn documents(
        &mut self,
        version: &VersionRef,
        _verified: &Verified,
        _tables: &[Table],
    ) -> Result<Documents, StepFailure> {
        self.step(PublicationStep::Documents)?;
        let id = DocumentId {
            origin: "ducklake:prod".to_owned(),
            snapshot: version.as_str().to_owned(),
        };
        let (schema, state) = empty_documents(&id);
        Ok(Documents {
            schema_document_id: id.clone(),
            schema: Some(schema),
            state_document_id: id,
            state,
            model_hash: Some("sha256:00".to_owned()),
        })
    }
}

/// What step 3 gives at `version`: no check, and the schema the documents name.
fn verified(version: &VersionRef) -> Verified {
    Verified {
        integrity: Integrity::default(),
        schema_document_id: DocumentId {
            origin: "ducklake:prod".to_owned(),
            snapshot: version.as_str().to_owned(),
        },
        schema: None,
        model_hash: Some("sha256:00".to_owned()),
        checks: Vec::new(),
        summaries: mergus_publish::Summaries::default(),
    }
}

/// A `catalog_schema` and a `catalog_state` of no relation, valid against Menura's schemas
/// (MG-REQ-0210.1), whose identifiers are `id`.
fn empty_documents(id: &DocumentId) -> (Vec<u8>, Vec<u8>) {
    let engine = mergus_catalog::EngineVersion {
        name: "duckdb".to_owned(),
        version: "1.4.2".to_owned(),
    };
    let schema = mergus_catalog::catalog_schema(id, &engine, &[]).document;
    let state = mergus_catalog::catalog_state(id, id, &[], &BTreeMap::new()).unwrap();
    (
        schema.to_string().into_bytes(),
        state.to_string().into_bytes(),
    )
}

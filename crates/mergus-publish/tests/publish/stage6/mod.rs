//! Stage 6: the publication steps in order, all or nothing, the level and the guarantee of
//! each gold table, the rollback window and the one direction of data (MG-REQ-0901,
//! MG-REQ-0902, MG-REQ-0904, MG-REQ-0911, MG-REQ-0522, MG-REQ-0502).

use mergus_contracts::Text;

#[cfg(test)]
mod documents;
#[cfg(test)]
mod evidence;
#[cfg(test)]
mod files;
#[cfg(test)]
pub(crate) mod fixture;
#[cfg(test)]
mod health;
#[cfg(test)]
mod integrity;
#[cfg(test)]
mod levels;
#[cfg(test)]
mod locked;
#[cfg(test)]
mod omitted;
#[cfg(test)]
mod pending;
#[cfg(test)]
mod propagation;
#[cfg(test)]
mod quality;
#[cfg(test)]
mod reused;
#[cfg(test)]
mod run;
#[cfg(test)]
mod secrets;
#[cfg(test)]
mod strict;
#[cfg(test)]
mod summary;
#[cfg(test)]
mod tables;
#[cfg(test)]
mod typed;

use std::collections::BTreeMap;
use std::time::Duration;

use fixture::{Checks, Files, Gold, Log, catalog, clock, done, kept, levels, stage, written};
use mergus_adapter::{VersionRef, WriteMode};
use mergus_catalog::{CatalogStore, ManifestId};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::Clock;
use mergus_publish::{PublicationStep, PublishError, Published, expire_gold, publish};
use mergus_sim::{SimClock, SimRandom};

/// The log of a publication of `a` and `b` that wrote both, with nothing published before.
const IN_ORDER: [&str; 14] = [
    "tests",
    "schema",
    "file envs/prod/pending/0af7651916cd43dd8448eb211c80319c.json",
    "write gold.a",
    "write gold.b",
    "commit",
    "integrity",
    "pin gold.a",
    "pin gold.b",
    "documents",
    "file ducklake%3Aprod/schema/1.json",
    "file ducklake%3Aprod/state/1.json",
    "file manifests/",
    "file envs/prod/latest",
];

/// Where each failure stops the log, by its index in [`IN_ORDER`], and the step it names.
const FAILURES: [(usize, PublicationStep); 12] = [
    (0, PublicationStep::Tests),
    (1, PublicationStep::Tests),
    (2, PublicationStep::Commit),
    (4, PublicationStep::Commit),
    (5, PublicationStep::Commit),
    (6, PublicationStep::Integrity),
    (8, PublicationStep::Tokens),
    (9, PublicationStep::Documents),
    (10, PublicationStep::Documents),
    (11, PublicationStep::Documents),
    (12, PublicationStep::Manifest),
    (13, PublicationStep::Pointer),
];

/// The signature of stage 6, the one entry of the runtime that takes the gold adapter.
type Stage6Fn = fn(
    &mergus_publish::Stage6<'_>,
    &mut dyn mergus_adapter::StorageAdapter,
    Vec<mergus_publish::GoldTable>,
    &mut dyn mergus_publish::PublicationChecks,
) -> Result<Option<Published>, PublishError>;

/// One world: the shared log, the fakes and the catalog.
struct World {
    log: Log,
    files: Files,
    gold: Gold,
    checks: Checks,
    clock: SimClock,
    random: SimRandom,
    /// `strict_integrity` of the project.
    strict: bool,
    /// The direct upstream models of each model.
    lineage: BTreeMap<String, Vec<String>>,
    /// The reason of each table in breach at publication (MG-REQ-0732.2).
    breaches: BTreeMap<String, String>,
    /// The witness of the secret values read, if any (MG-REQ-0145).
    witness: Option<mergus_security::Witness>,
}

#[cfg(test)]
impl World {
    fn new() -> Self {
        let log = Log::default();
        Self {
            files: Files::new(&log),
            gold: Gold::new(&log),
            checks: Checks::new(&log),
            clock: clock(),
            random: SimRandom::new(7),
            strict: false,
            lineage: BTreeMap::new(),
            breaches: BTreeMap::new(),
            witness: None,
            log,
        }
    }

    /// Publishes `tables` of models `a` and `b` at level A.
    fn publish(
        &mut self,
        tables: Vec<mergus_publish::GoldTable>,
    ) -> Result<Published, PublishError> {
        let store = catalog(&self.files);
        let levels = levels(&["a", "b"]);
        let mut stage = stage(&store, &levels, &self.clock, &self.random);
        stage.strict_integrity = self.strict;
        stage.lineage = &self.lineage;
        stage.breaches = &self.breaches;
        stage.witness = self.witness.as_ref();
        done(publish(&stage, &mut self.gold, tables, &mut self.checks))
    }

    fn latest(&self) -> Option<ManifestId> {
        catalog(&self.files).latest("prod").unwrap()
    }

    fn manifest(&self, id: &ManifestId) -> MergusManifest {
        let bytes = catalog(&self.files).read_manifest(id).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    /// The log with the manifest identifier cut from its file entry.
    fn entries(&self) -> Vec<String> {
        self.log
            .entries()
            .into_iter()
            .map(|entry| match entry.find("manifests/") {
                Some(at) => entry[..at + "manifests/".len()].to_owned(),
                None => entry,
            })
            .collect()
    }

    /// Makes the call at `index` of [`IN_ORDER`] fail.
    fn fail_at(&mut self, index: usize) {
        let entry = IN_ORDER[index];
        match entry {
            "tests" | "schema" | "integrity" | "documents" => self.checks.fail = Some(entry),
            _ if entry.starts_with("file ") => {
                // By directory, so that a later publication fails at the same step; the
                // pending record and the pointer share theirs.
                let file = entry.trim_start_matches("file ");
                let part = match file.rsplit_once('/') {
                    Some((dir, _)) if !file.starts_with("envs/") => dir,
                    _ => file,
                };
                self.files.fail_on(part);
            }
            _ => self.gold.fail = Some(entry.to_owned()),
        }
    }
}

#[test]
fn mg_req_0901_publication_steps_in_order() {
    let mut world = World::new();
    let published = world.publish(vec![written("a"), written("b")]).unwrap();
    assert_eq!(world.entries(), IN_ORDER);
    assert_eq!(published.version, VersionRef::new("1"));
    assert_eq!(world.latest().as_ref(), Some(&published.manifest_id));
    // Step 3 runs on the version committed in step 2 (MG-REQ-0234).
    assert_eq!(world.checks.checked, ["integrity 1"]);

    for (index, step) in FAILURES {
        let mut world = World::new();
        world.fail_at(index);
        let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
        assert_eq!(world.entries(), IN_ORDER[..=index], "failure at {index}");
        assert_eq!(error.step(), Some(step), "failure at {index}");
    }
}

/// MG-REQ-0720.2: the schema gate runs in step 1, after the tests and before step 2; when it
/// blocks, nothing is committed and every error is `MG-0209`.
#[test]
fn mg_req_0720_2_blocked_schema_gate_commits_nothing() {
    let mut world = World::new();
    let blocked = mergus_plan::GateError {
        gate: mergus_plan::Gate::SchemaGate,
        code: "MG-0209",
        model: None,
        step: None,
        message: Text::verbatim("Menura `validate` reports `E0A-01` at `/relations/0`: broken"),
        fix: Text::verbatim("change the model"),
    };
    world.checks.schema = vec![blocked.clone(), blocked];
    let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
    assert_eq!(world.entries(), IN_ORDER[..2]);
    assert_eq!(error.step(), Some(PublicationStep::Tests));
    assert_eq!(error.code(), "MG-0209");
    assert!(matches!(&error, PublishError::SchemaGate(errors) if errors.len() == 2));
    assert!(world.gold.written.is_empty());
    assert!(world.latest().is_none());
}

#[test]
fn mg_req_0901_manifest_written_before_the_pointer_moves() {
    let mut world = World::new();
    let published = world.publish(vec![written("a"), written("b")]).unwrap();
    let path = format!("file manifests/{}.json", published.manifest_id.as_str());
    let log = world.log.entries();
    let manifest = log.iter().position(|entry| *entry == path).unwrap();
    let pointer = log
        .iter()
        .position(|entry| entry == "file envs/prod/latest")
        .unwrap();
    assert!(manifest < pointer);
}

/// A failure before the commit commits nothing; a failure after it publishes nothing: the
/// pointer stays where it was, and the rows it committed never reach a later publication
/// (MG-REQ-0902.1 to .3).
#[test]
fn mg_req_0902_run_publishes_all_or_nothing() {
    let mut world = World::new();
    world.gold.fail = Some("write gold.b".to_owned());
    world.publish(vec![written("a"), written("b")]).unwrap_err();
    assert!(!world.log.entries().contains(&"commit".to_owned()));
    assert_eq!(world.latest(), None);

    for index in [6, 8, 9, 10, 11, 12, 13] {
        let mut world = World::new();
        let first = world.publish(vec![written("a"), written("b")]).unwrap();
        world.fail_at(index);
        world.publish(vec![written("a"), written("b")]).unwrap_err();
        assert_eq!(
            world.latest().as_ref(),
            Some(&first.manifest_id),
            "failure at {index}"
        );
    }
    pending::failed_rows_never_reach_a_kept_table();
    pending::append_lands_on_published_rows();
    pending::record_lists_restored_tables();
    pending::unnamed_table_is_replaced();
    pending::locked_record_is_skipped();
    pending::record_deleted_after_its_lock_is_not_restored();
}

/// A success publishes every table of the plan, the one this run did not write included, all
/// in the one committed version.
#[test]
fn mg_req_0902_run_publishes_every_table() {
    let mut world = World::new();
    let first = world.publish(vec![written("a"), written("b")]).unwrap();
    let second = world.publish(vec![kept("a"), written("b")]).unwrap();
    let manifest = world.manifest(&second.manifest_id);
    let names: Vec<_> = manifest
        .tables
        .iter()
        .map(|table| table.name.as_str())
        .collect();
    assert_eq!(names, ["a", "b"]);
    assert_eq!(
        manifest.previous_manifest_id.as_deref(),
        Some(first.manifest_id.as_str())
    );
    let a = &manifest.tables[0];
    let b = &manifest.tables[1];
    assert_eq!(
        a.data_token.as_deref(),
        Some("1"),
        "a last changed at version 1"
    );
    assert_eq!(b.data_token.as_deref(), Some("2"));
    assert_eq!(a.data_version.as_deref(), Some("2"));
    assert_eq!(b.data_version.as_deref(), Some("2"));
    assert_eq!(manifest.catalogs.len(), 1);
    assert_eq!(manifest.catalogs[0].snapshot_id, "2");
    assert_eq!(
        world.gold.written,
        [
            ("gold.a".to_owned(), WriteMode::Replace, 3),
            ("gold.b".to_owned(), WriteMode::Replace, 3),
            ("gold.b".to_owned(), WriteMode::Replace, 3),
        ]
    );
}

#[test]
fn mg_req_0904_rollback_window_kept() {
    let mut world = World::new();
    let day = Duration::from_secs(86_400);
    world.publish(vec![written("a"), written("b")]).unwrap();
    world.clock.advance(6 * day);
    world.publish(vec![written("a"), kept("b")]).unwrap();
    world.clock.advance(3 * day);
    world.publish(vec![written("a"), kept("b")]).unwrap();
    world.clock.advance(day);

    let files = &world.files;
    let store: CatalogStore<'_> = catalog(files);
    let window = Duration::from_secs(7 * 86_400);
    let now = world.clock.now();
    let retention = expire_gold(&mut world.gold, &store, "prod", now, window).unwrap();
    // Version 1 is in the first manifest only, out of the window since day 7; `b` of the
    // live manifest still reads version 1 as its token, but is pinned at version 3.
    let versions: Vec<_> = retention.live.iter().map(VersionRef::as_str).collect();
    assert_eq!(versions, ["2", "3"]);
    assert_eq!(retention.rollback_window, window);
    assert_eq!(world.gold.retention, Some(retention));

    // Within the window of the first manifest, its version is kept too.
    let mut world = World::new();
    world.publish(vec![written("a"), written("b")]).unwrap();
    world.clock.advance(6 * day);
    world.publish(vec![written("a"), kept("b")]).unwrap();
    let store = catalog(&world.files);
    let now = world.clock.now();
    let retention = expire_gold(&mut world.gold, &store, "prod", now, window).unwrap();
    let versions: Vec<_> = retention.live.iter().map(VersionRef::as_str).collect();
    assert_eq!(versions, ["1", "2"]);
}

#[test]
fn mg_req_0502_data_flows_one_way() {
    let mut world = World::new();
    world.publish(vec![written("a"), written("b")]).unwrap();
    let before = world.log.entries().len();
    world.publish(vec![written("a"), kept("b")]).unwrap();
    let gold: Vec<_> = world
        .log
        .entries()
        .into_iter()
        .skip(before)
        .filter(|entry| {
            !entry.starts_with("file ")
                && !["tests", "schema", "integrity", "documents"].contains(&entry.as_str())
        })
        .collect();
    // Gold is written only from the candidates handed to stage 6, then committed and pinned.
    // Nothing is read back from gold or expired by the publication.
    assert_eq!(gold, ["write gold.a", "commit", "pin gold.a", "pin gold.b"]);
    let last = world.gold.written.last().cloned();
    assert_eq!(last, Some(("gold.a".to_owned(), WriteMode::Replace, 3)));
    assert_eq!(world.gold.written.len(), 3);
    // Stage 6 takes the gold adapter; no other stage of the runtime's API does.
    let _: Stage6Fn = publish;
}

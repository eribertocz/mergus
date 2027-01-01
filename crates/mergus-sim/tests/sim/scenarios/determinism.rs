//! MG-REQ-0149, INV-10: the same project, the same input data and the same version give the
//! same tokens, hashes, manifests and catalog documents, on every platform. A fixed project
//! of three gold models is planned and published twice, its models and its rows given in an
//! order a seed shuffles; what it outputs is compared byte for byte with the outputs of Linux
//! x86_64, committed in
//! `crates/mergus-sim/tests/fixtures/determinism/linux-x86_64.txt`. CI runs this test on
//! every platform of MG-REQ-1606.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use mergus_adapter::{VersionRef, WriteMode};
use mergus_catalog::{DocumentKind, EngineVersion, SchemaColumn, SchemaRelation, document_id};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table, TableLevel};
use mergus_plan::{PlanModel, PlanRequest, StepFailure, plan};
use mergus_ports::{CancelToken, Random, SqlText, sql};
use mergus_publish::{
    Documents, Integrity, Previous, PublicationChecks, Stage6, Verified, publish,
};
use mergus_quality::Gate;
use mergus_sim::{Scenario, SimRandom, Violation};
use serde_json::Value;

use crate::scenarios::lake::stream;
use crate::scenarios::world::{ENVIRONMENT, World, catalog, entry};
use crate::scenarios::{Campaign, ensure, guarded, simulate};
use mergus_catalog::CatalogStore;

/// The outputs of Linux x86_64, the reference of every platform (MG-REQ-0149).
const LINUX_X86_64: &[u8] = include_bytes!("../../fixtures/determinism/linux-x86_64.txt");

/// The models of the project: name, level and the tables it reads.
const PROJECT: [(&str, TableLevel, &[&str]); 3] = [
    ("dim_customer", TableLevel::A, &[]),
    ("fact_sales", TableLevel::C, &["dim_customer", "stg_orders"]),
    ("stg_orders", TableLevel::B, &["raw.orders"]),
];

/// What each publication writes, by model: the rows replacing the table; a model absent
/// from a publication is kept, with its token.
const RUNS: [&[(&str, &[i64])]; 2] = [
    &[
        ("dim_customer", &[3, 1, 2]),
        ("fact_sales", &[30, 10, 20, 40]),
        ("stg_orders", &[7, 5, 6]),
    ],
    &[("fact_sales", &[50, 30, 10, 20, 40])],
];

/// The Mergus version of the plan and the manifests.
const VERSION: &str = "0.5.0";

/// Everything the project outputs when its inputs come in the order `seed` shuffles: the
/// plan, then, for each publication, its manifest and catalog documents, each after a line
/// naming it.
fn outputs(seed: u64) -> Vec<u8> {
    let random = SimRandom::new(seed);
    let mut models: Vec<PlanModel> = PROJECT.iter().map(model).collect();
    shuffle(&random, &mut models);
    let selected: BTreeSet<String> = models.iter().map(|model| model.name.clone()).collect();
    let mut request = PlanRequest::new(VERSION, ENVIRONMENT, selected);
    request.versions.insert("raw.orders".to_owned(), None);
    let planned = plan(&models, &request).unwrap();
    let mut out = Vec::new();
    section(&mut out, "plan", &planned.bytes());
    let names: Vec<String> = PROJECT
        .iter()
        .map(|(name, ..)| (*name).to_owned())
        .collect();
    let levels: Vec<TableLevel> = PROJECT.iter().map(|(_, level, _)| *level).collect();
    let world = World::named(&names, &levels);
    let order: Vec<String> = planned
        .document()
        .steps
        .iter()
        .map(|step| step.model.clone())
        .collect();
    let mut counts = BTreeMap::new();
    for (index, run) in RUNS.iter().enumerate() {
        let published = Run {
            world: &world,
            order: &order,
            writes: run,
            random: &random,
            index,
        }
        .publish(&mut counts);
        let stored = catalog(&*world.files);
        let bytes = stored.read_manifest(&published).unwrap();
        section(&mut out, &format!("manifest {index}"), &bytes);
        let manifest: MergusManifest = serde_json::from_slice(&bytes).unwrap();
        for (name, kind, id) in [
            ("schema", DocumentKind::Schema, manifest.schema_document_id),
            ("state", DocumentKind::State, manifest.state_document_id),
        ] {
            let document = stored.read_document(kind, &id).unwrap();
            section(&mut out, &format!("catalog_{name} {index}"), &document);
        }
    }
    out
}

/// One publication of the project.
struct Run<'a> {
    world: &'a World,
    /// The gold tables, in the order of the plan's steps.
    order: &'a [String],
    writes: &'a [(&'a str, &'a [i64])],
    /// The shuffle of the rows.
    random: &'a dyn Random,
    /// Its number, which alone draws the manifest identifier.
    index: usize,
}

impl Run<'_> {
    /// Publishes the tables with the writes of the run, their rows shuffled; `counts` holds
    /// the row count of each table, which a kept table keeps.
    fn publish(&self, counts: &mut BTreeMap<String, i64>) -> mergus_catalog::ManifestId {
        let (world, writes, random) = (self.world, self.writes, self.random);
        let tables = self.order.iter().map(|name| {
            let rows = writes
                .iter()
                .find(|(model, _)| model == name)
                .map(|(_, rows)| {
                    let mut rows = rows.to_vec();
                    shuffle(random, &mut rows);
                    rows
                });
            if let Some(rows) = &rows {
                counts.insert(name.clone(), i64::try_from(rows.len()).unwrap());
            }
            let mut entry = entry(name);
            entry.row_count = counts.get(name).copied();
            mergus_publish::GoldTable {
                model: name.clone(),
                entry,
                write: rows.map(|rows| (WriteMode::Replace, stream(rows).into())),
            }
        });
        let tables = tables.collect::<Vec<_>>();
        let catalog = catalog(&*world.files);
        let (manifest_random, previous) = (
            SimRandom::new(u64::try_from(self.index).unwrap()),
            Previous::read(&catalog, ENVIRONMENT).unwrap(),
        );
        let stage = stage6(world, &catalog, &manifest_random, previous.as_ref());
        let mut gold = world.lake.reader();
        publish(&stage, &mut gold, tables, &mut Described)
            .unwrap()
            .unwrap()
            .manifest_id
    }
}

/// The publication of the world's run into `catalog`, drawing the manifest identifier from
/// `random`, on the manifest `previous`.
fn stage6<'a>(
    world: &'a World,
    catalog: &'a CatalogStore<'a>,
    random: &'a SimRandom,
    previous: Option<&'a Previous>,
) -> Stage6<'a> {
    Stage6 {
        catalog,
        environment: ENVIRONMENT,
        levels: &world.levels,
        run_id: "0af7651916cd43dd8448eb211c80319c",
        mergus_version: VERSION,
        rollback_window: Duration::from_secs(7 * 86_400),
        clock: &*world.clock,
        random,
        strict_integrity: false,
        lineage: Box::leak(Box::new(BTreeMap::new())),
        names: true,
        location: "/gold",
        previous,
        cancel: Box::leak(Box::new(CancelToken::new())),
        witness: None,
        copied: std::collections::BTreeSet::new(),
        data_paths: std::collections::BTreeMap::new(),
        reused: std::collections::BTreeSet::new(),
        base_manifest_id: None,
        source_commit: None,
        lease: None,
        replaces_others: true,
        breaches: Box::leak(Box::default()),
        older: Box::leak(Box::default()),
        shapes: std::collections::BTreeMap::new(),
        takes: Box::leak(Box::default()),
    }
}

/// The model `name` at `level` reading `inputs`.
fn model((name, _, inputs): &(&str, TableLevel, &[&str])) -> PlanModel {
    PlanModel {
        name: (*name).to_owned(),
        model_id: format!("mdl_{:a<16}", name.replace('_', "")),
        code: sql!(
            "select * from {inputs}\n",
            inputs = SqlText::external(inputs.join(", "))
        )
        .into(),
        config: BTreeMap::from([("refresh".to_owned(), Value::from("full"))]),
        inputs: inputs
            .iter()
            .map(|input| ((*input).to_owned(), (*input).to_owned()))
            .collect(),
        published: true,
        steps: Vec::new(),
    }
}

/// Shuffles `items` with `random` (Fisher–Yates).
fn shuffle<T>(random: &dyn Random, items: &mut [T]) {
    for last in (1..items.len()).rev() {
        let bound = u64::try_from(last + 1).unwrap();
        items.swap(last, usize::try_from(random.next_u64() % bound).unwrap());
    }
}

/// Appends `bytes` to `out` after a line naming them.
fn section(out: &mut Vec<u8>, name: &str, bytes: &[u8]) {
    out.extend_from_slice(format!("== {name}\n").as_bytes());
    out.extend_from_slice(bytes);
    out.push(b'\n');
}

/// Publication checks that pass and build the catalog documents of the tables.
struct Described;

impl PublicationChecks for Described {
    fn run_tests(&mut self) -> Result<Gate, StepFailure> {
        Ok(Gate::default())
    }

    fn check_schema(&mut self) -> Result<Vec<mergus_plan::GateError>, StepFailure> {
        Ok(Vec::new())
    }

    fn describe(&mut self, version: &VersionRef) -> Result<Verified, StepFailure> {
        Ok(Verified {
            integrity: Integrity::default(),
            schema_document_id: document_id("ducklake", ENVIRONMENT, version.as_str()).unwrap(),
            schema: None,
            model_hash: Some("sha256:00".to_owned()),
            checks: Vec::new(),
            summaries: mergus_publish::Summaries::default(),
        })
    }

    fn check_integrity(
        &mut self,
        _version: &VersionRef,
        _verified: &Verified,
    ) -> Result<Integrity, StepFailure> {
        Ok(Integrity::default())
    }

    fn documents(
        &mut self,
        version: &VersionRef,
        _verified: &Verified,
        tables: &[Table],
    ) -> Result<Documents, StepFailure> {
        let id = document_id("ducklake", ENVIRONMENT, version.as_str()).unwrap();
        let relations: Vec<SchemaRelation> = tables
            .iter()
            .map(|table| SchemaRelation {
                source: table.name.clone(),
                columns: vec![SchemaColumn {
                    name: "n".to_owned(),
                    storage_type: "BIGINT".to_owned(),
                }],
                not_null: BTreeSet::from(["n".to_owned()]),
            })
            .collect();
        let engine = EngineVersion {
            name: "duckdb".to_owned(),
            version: "1.4.2".to_owned(),
        };
        let schema = mergus_catalog::catalog_schema(&id, &engine, &relations).document;
        let state = mergus_catalog::catalog_state(&id, &id, tables, &BTreeMap::new()).unwrap();
        Ok(Documents {
            schema_document_id: id.clone(),
            schema: Some(mergus_contracts::canonical_json(&schema).into_bytes()),
            state_document_id: id,
            state: mergus_contracts::canonical_json(&state).into_bytes(),
            model_hash: Some("sha256:00".to_owned()),
        })
    }
}

/// The scenario of INV-10.
const CAMPAIGN: Campaign = Campaign {
    name: "determinism",
    points: &[],
    invariants: &["MG-REQ-0149"],
};

/// INV-10 over the orders of the inputs the seeds draw: each gives the outputs of Linux
/// x86_64.
pub struct SameOutputs;

impl Scenario for SameOutputs {
    type Step = ();
    type State = u64;

    fn generate(&self, _random: &dyn Random) -> Vec<()> {
        vec![()]
    }

    fn start(&self, seed: u64) -> u64 {
        seed
    }

    fn apply(&self, seed: &mut u64, (): &()) -> Result<(), Violation> {
        let seed = *seed;
        guarded(|| {
            ensure(outputs(seed) == LINUX_X86_64, || {
                format!("the inputs in the order of seed {seed} change the outputs")
            })
        })
    }
}

#[test]
fn mg_req_0149_identical_outputs_for_identical_inputs() {
    let reference = outputs(0);
    assert!(
        reference == LINUX_X86_64,
        "the outputs differ from those of Linux x86_64:\n{}",
        String::from_utf8_lossy(&reference)
    );
    simulate(&CAMPAIGN, SameOutputs);
}

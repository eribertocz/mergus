//! MG-REQ-0905: every failure of stage 6 carries its own code; a cancelled publication
//! publishes nothing; the published manifest is read once, before step 1.

use std::sync::Arc;

use arrow::array::{Float64Array, RecordBatch, RecordBatchIterator};
use arrow::datatypes::{DataType, Field, Schema};
use mergus_adapter::{BatchStream, WriteMode};
use mergus_adapter_ducklake::{Beside, Publication};
use mergus_ports::CancelToken;
use mergus_publish::{
    Candidate, GOLD_STORAGE, GoldTable, Previous, PublicationStep, PublishError, UNSTORABLE_TYPE,
    publish,
};

use super::fixture::{GOLD, catalog, done, entry, levels, stage, written};
use super::{FAILURES, IN_ORDER, World};

/// The code of another publication that moved the pointer first: exit code 4.
const LOST_RACE: &str = "MG-0201";

/// The code of a defect of Mergus: exit code 10.
const INTERNAL: &str = "MG-1304";

/// Publishes `a` and `b` in `world` with the run's `cancel` token.
fn publish_cancelled(world: &mut World, cancel: &CancelToken) -> Option<String> {
    let store = catalog(&world.files);
    let levels = levels(&["a", "b"]);
    let mut stage = stage(&store, &levels, &world.clock, &world.random);
    stage.cancel = cancel;
    let tables = vec![written("a"), written("b")];
    publish(&stage, &mut world.gold, tables, &mut world.checks)
        .unwrap()
        .map(|published| published.manifest_id.as_str().to_owned())
}

/// A failure of the store, of a catalog file or of the pointer has its own code,
/// never the code of a defect of Mergus.
#[test]
fn mg_req_0905_stage6_failures_are_typed() {
    for (index, step) in FAILURES {
        let entry = IN_ORDER[index];
        let mut world = World::new();
        world.fail_at(index);
        let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
        assert_eq!(error.step(), Some(step), "{entry}");
        let caller = ["tests", "schema", "describe", "integrity", "documents"].contains(&entry);
        let code = if caller { "MG-0207" } else { GOLD_STORAGE };
        assert_eq!(error.code(), code, "{entry}: {error}");
        assert_ne!(error.code(), INTERNAL, "{entry}: {error}");
    }
}

/// MG-REQ-0905.1: a gold that cannot be written fails with `MG-0902`, naming the gold
/// location, the operation and the storage's own message.
#[test]
fn mg_req_0905_1_gold_failure_names_location_and_operation() {
    for (fail, operation) in [("commit", "commit"), ("write gold.b", "write `gold.b`")] {
        let mut world = World::new();
        world.gold.fail = Some(fail.to_owned());
        let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
        assert!(matches!(error, PublishError::Gold { .. }), "{error}");
        assert_eq!(error.code(), GOLD_STORAGE);
        assert_eq!(GOLD_STORAGE, "MG-0902");
        let message = error.to_string();
        assert!(message.contains(&format!("`{GOLD}`")), "{message}");
        assert!(message.contains(operation), "{message}");
        assert!(message.contains(&format!("`{fail}` failed")), "{message}");
        assert_eq!(world.latest(), None);
    }
}

/// MG-REQ-0905.3: a candidate column of a type gold does not store exactly fails with
/// `MG-0903`, naming the model, the column and the type, before anything is tested or
/// committed.
#[test]
fn mg_req_0905_3_unstorable_type_stops_before_step_1() {
    let schema = Arc::new(Schema::new(vec![Field::new(
        "amount",
        DataType::Float64,
        false,
    )]));
    let batch = RecordBatch::try_new(
        Arc::clone(&schema),
        vec![Arc::new(Float64Array::from(vec![1.5]))],
    )
    .unwrap();
    let floats = GoldTable {
        model: "b".to_owned(),
        entry: entry("b"),
        write: Some((
            WriteMode::Replace,
            Candidate::from(
                Box::new(RecordBatchIterator::new(vec![Ok(batch)], schema)) as BatchStream
            ),
        )),
    };
    let mut world = World::new();
    let error = world.publish(vec![written("a"), floats]).unwrap_err();
    assert!(
        matches!(error, PublishError::UnstorableType { .. }),
        "{error}"
    );
    assert_eq!(error.code(), UNSTORABLE_TYPE);
    assert_eq!(UNSTORABLE_TYPE, "MG-0903");
    let message = error.to_string();
    for named in ["`b`", "`amount`", "`Float64`"] {
        assert!(message.contains(named), "{message}");
    }
    assert!(world.log.entries().is_empty(), "{:?}", world.log.entries());
}

/// MG-REQ-0905.4: the cancel token is checked before each step; a publication cancelled
/// during a step, or whose step fails once it is cancelled, publishes nothing.
#[test]
fn mg_req_0905_4_cancelled_publication_publishes_nothing() {
    let cancel = CancelToken::new();
    cancel.cancel();
    let mut world = World::new();
    assert_eq!(publish_cancelled(&mut world, &cancel), None);
    assert!(world.log.entries().is_empty(), "{:?}", world.log.entries());

    for (step, fails) in [("tests", false), ("integrity", false), ("integrity", true)] {
        let mut world = World::new();
        let first = world.publish(vec![written("a"), written("b")]).unwrap();
        let cancel = CancelToken::new();
        world.checks.cancel = Some((step, cancel.clone()));
        world.checks.fail = fails.then_some(step);
        let from = world.log.entries().len();
        assert_eq!(publish_cancelled(&mut world, &cancel), None, "{step}");
        let log = world.log.entries()[from..].to_vec();
        assert_eq!(log.last().map(String::as_str), Some(step), "{log:?}");
        assert_eq!(world.latest().as_ref(), Some(&first.manifest_id), "{step}");
    }
}

/// MG-REQ-0905.5: the published manifest is read once, before step 1: a publication that
/// another writer overtakes after that read fails with `MG-0201`, before it writes anything.
#[test]
fn mg_req_0905_5_overtaken_publication_writes_nothing() {
    let mut world = World::new();
    world.publish(vec![written("a"), written("b")]).unwrap();
    let read = Previous::read(&catalog(&world.files), "prod").unwrap();
    let overtaking = world.publish(vec![written("a"), written("b")]).unwrap();
    let from = world.log.entries().len();
    let store = catalog(&world.files);
    let levels = levels(&["a", "b"]);
    let mut stage = stage(&store, &levels, &world.clock, &world.random);
    stage.previous = read.as_ref();
    let tables = vec![written("a"), written("b")];
    let error = done(publish(&stage, &mut world.gold, tables, &mut world.checks)).unwrap_err();
    assert_eq!(error.step(), Some(PublicationStep::Commit), "{error}");
    assert_eq!(error.code(), LOST_RACE, "{error}");
    assert_eq!(world.latest().as_ref(), Some(&overtaking.manifest_id));
    assert_eq!(world.log.entries()[from..], ["tests", "schema"]);
}

/// Another publication of the environment that commits after this one looked: the commit of this
/// one is undone (MG-REQ-0906.2).
#[test]
fn mg_req_0906_2_the_commit_of_an_overtaken_publication_is_undone() {
    let mut world = World::new();
    world.gold.first = Some(Beside {
        views: Vec::new(),
        takes: std::collections::BTreeSet::new(),
        publication: Some(Publication {
            environment: "prod".to_owned(),
            manifest_id: "1".repeat(32),
            document: String::new(),
            after: None,
        }),
        ..Beside::default()
    });
    let error = world.publish(vec![written("a"), written("b")]).unwrap_err();
    assert_eq!(error.code(), LOST_RACE, "{error}");
    assert_eq!(world.gold.version, 0);
    assert_eq!(world.latest(), None);
}

//! MG-REQ-1209: a manifest of an environment whose gold is `prod`'s copies the `prod` entries
//! it reuses next to the tables it computed, pinned at its one new snapshot, and says what it
//! was built from.

use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, PinKind, TableLevel};
use mergus_publish::{GoldTable, PublicationStep, PublicationStore as _, PublishError, publish};
use mergus_sim::SimRandom;

use super::fixture::{
    Checks, Files, Gold, Log, catalog, clock, done, kept, levels, stage, written,
};

/// `a`, computed by this run, and `b`, copied from the `prod` manifest, where it last
/// changed at the snapshot 7.
fn tables() -> Vec<GoldTable<'static>> {
    let mut copied = kept("b");
    copied.entry.level = TableLevel::A;
    copied.entry.data_token = Some("7".to_owned());
    copied.entry.data_version = Some("7".to_owned());
    copied.entry.row_count = Some(11);
    vec![written("a"), copied]
}

#[test]
fn mg_req_1209_reused_entry_pinned_at_the_new_snapshot() {
    let log = Log::default();
    let files = Files::new(&log);
    let catalog = catalog(&files);
    let levels = levels(&["a", "b"]);
    let (clock, random) = (clock(), SimRandom::new(3));
    let mut stage = stage(&catalog, &levels, &clock, &random);
    stage.environment = "staging";
    stage.previous = None;
    stage.reused.insert("b".to_owned());
    stage.base_manifest_id = Some("7c9e6679f4f84f5ab2e0b7a1c3d4e5f6");
    stage.source_commit = Some("3f786850e387550fdab836ed7e6dc881de23001b");
    let mut gold = Gold::new(&log);
    // `prod` committed the snapshot 9 last.
    gold.version = 9;
    let mut checks = Checks::new(&log);
    let published = done(publish(&stage, &mut gold, tables(), &mut checks)).unwrap();

    // MG-REQ-1209.1: the copied table's token is checked at the new snapshot, once committed.
    let entries = log.entries();
    let commit = entries.iter().position(|e| e == "commit").unwrap();
    let checked = entries
        .iter()
        .position(|e| e == "unchanged gold.b 7 10")
        .unwrap();
    assert!(checked > commit, "{entries:?}");
    assert_eq!(published.version.unwrap().as_str(), "10");

    let bytes = catalog.read_manifest(&published.manifest_id).unwrap();
    let manifest: MergusManifest = serde_json::from_slice(&bytes).unwrap();
    let b = manifest.tables.iter().find(|t| t.name == "b").unwrap();
    // Its entry is the copied one, with its token, at the new version and pin.
    assert_eq!(b.data_token.as_deref(), Some("7"));
    assert_eq!(b.row_count, Some(11));
    assert_eq!(b.data_version.as_deref(), Some("10"));
    assert_eq!(b.pin.snapshot_id.as_deref(), Some("10"), "{b:?}");
    // MG-REQ-1209.2 and MG-REQ-1209.3: what the manifest was built from.
    assert_eq!(
        manifest.base_manifest_id.as_deref(),
        Some("7c9e6679f4f84f5ab2e0b7a1c3d4e5f6")
    );
    assert_eq!(
        manifest.source_commit.as_deref(),
        Some("3f786850e387550fdab836ed7e6dc881de23001b")
    );
}

#[test]
fn mg_req_1209_reused_table_written_by_prod_stops_the_run() {
    let log = Log::default();
    let files = Files::new(&log);
    let catalog = catalog(&files);
    let levels = levels(&["a", "b"]);
    let (clock, random) = (clock(), SimRandom::new(3));
    let mut stage = stage(&catalog, &levels, &clock, &random);
    stage.environment = "staging";
    stage.previous = None;
    stage.reused.insert("b".to_owned());
    let mut gold = Gold::new(&log);
    gold.version = 9;
    let mut checks = Checks::new(&log);
    gold.besides.moved.push("gold.b".to_owned());
    let error = done(publish(&stage, &mut gold, tables(), &mut checks)).unwrap_err();

    // `prod` wrote `b` since the plan: `MG-1207`, and nothing reaches readers.
    assert_eq!(error.code(), "MG-1207");
    assert_eq!(error.step(), Some(PublicationStep::Commit));
    assert!(matches!(error, PublishError::Check { .. }));
    assert!(error.to_string().contains("`b`"), "{error}");
    assert_eq!(catalog.latest("staging").unwrap(), None);
    // Its data is in the store, and nobody ends it: the publication is taken out.
    let last: Vec<String> = log.entries().into_iter().rev().take(2).collect();
    assert_eq!(last, ["withdraw staging", "unchanged gold.b 7 10"]);
    assert_eq!(gold.left("staging").unwrap(), None);
}

/// `a`, computed by this run, and `b`, copied from the `prod` manifest of another gold, where
/// its version is `version` and its pin the snapshot 7.
fn beside(version: &str) -> Vec<GoldTable<'static>> {
    let mut tables = tables();
    let copy = &mut tables[1].entry;
    copy.location = "/prod/lake/".to_owned();
    copy.data_version = Some(version.to_owned());
    copy.pin.kind = PinKind::DucklakeSnapshot;
    copy.pin.snapshot_id = Some("7".to_owned());
    tables
}

/// The manifest of a run of `dev-ana` that publishes `tables`, of which it copies `copied`.
fn dev(tables: Vec<GoldTable<'_>>, copied: &[&str]) -> Result<MergusManifest, String> {
    let log = Log::default();
    let files = Files::new(&log);
    let catalog = catalog(&files);
    let levels = levels(&["a", "b"]);
    let (clock, random) = (clock(), SimRandom::new(3));
    let mut stage = stage(&catalog, &levels, &clock, &random);
    stage.environment = "dev-ana";
    stage.previous = None;
    stage.copied = copied.iter().map(|name| (*name).to_owned()).collect();
    let (mut gold, mut checks) = (Gold::new(&log), Checks::new(&log));
    let published = done(publish(&stage, &mut gold, tables, &mut checks));
    let published = published.map_err(|error| error.to_string())?;
    let bytes = catalog.read_manifest(&published.manifest_id).unwrap();
    Ok(serde_json::from_slice(&bytes).unwrap())
}

/// INV-01 holds each table at its own version: the committed one, or for a copy of another gold
/// the one its entry pins (MG-REQ-1202.1, MG-REQ-0258.4).
#[test]
fn mg_req_1202_1_a_copy_of_another_gold_keeps_its_pin() {
    let manifest = dev(beside("7"), &["b"]).unwrap();
    assert_eq!(manifest.tables[1], beside("7")[1].entry);
    let catalogs = manifest.catalogs.iter();
    let catalogs: Vec<_> = catalogs
        .map(|it| (it.location.as_str(), it.snapshot_id.as_str()))
        .collect();
    let committed = manifest.tables[0].pin.snapshot_id.as_deref().unwrap();
    assert_ne!(committed, "7");
    assert_eq!(catalogs, [("/gold/lake/", committed), ("/prod/lake/", "7")]);

    // A copy read at another version than its pin, and one that pins nothing.
    let mut unpinned = beside("7");
    unpinned[1].entry.pin.kind = PinKind::Live;
    unpinned[1].entry.pin.snapshot_id = None;
    for tables in [beside("6"), unpinned] {
        let error = dev(tables, &["b"]).unwrap_err();
        assert!(error.contains("the table `b` is not read at"), "{error}");
    }
}

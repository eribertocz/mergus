//! The level of each gold table, computed at stage 2 and stored in the manifest
//! (MG-REQ-0911), and its guarantee (MG-REQ-0522).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_adapter::{Capabilities, Versioning};
use mergus_contracts::generated::mergus_manifest_v1::{PinKind, TableLevel};
use mergus_cycle::{ReadPorts, plan_project, read_project};
use mergus_plan::PlanRequest;
use mergus_ports::FileSystem;
use mergus_ports::real::RealSqlParser;
use mergus_publish::{
    GoldTable, Guarantee, PublishError, TableMode, guarantee, plan_levels, publish, table_level,
};
use mergus_sim::{SimFileSystem, SimRandom, WrittenModel};

use crate::stage6::fixture::{
    Checks, Files, Gold, Log, catalog, clock, done, entry, stage, written,
};

fn capabilities(versioning: Versioning, multi_table_transactions: bool) -> Capabilities {
    Capabilities {
        versioning,
        multi_table_transactions,
        ..Capabilities::default()
    }
}

/// A project with two gold models and one intermediate model.
fn project() -> SimFileSystem {
    let files = SimFileSystem::new();
    let reads = ["intermediate.stg_orders"];
    let count = "SELECT count(*) AS n FROM stg_orders";
    let id = ["id: int32"];
    let models = [
        WrittenModel::sql(reads[0], &[], &id, "SELECT 1 AS id"),
        WrittenModel::sql(
            "gold.sales.orders",
            &reads,
            &id,
            "SELECT id FROM stg_orders",
        ),
        WrittenModel::sql("gold.sales.totals", &reads, &["\"n\": int64"], count),
    ];
    for (path, text) in [("code/project.toml", "name = \"sales\"\n")]
        .map(|(path, text)| (path.to_owned(), text.to_owned()))
        .into_iter()
        .chain(models.iter().flat_map(WrittenModel::files))
    {
        let path = Path::new("/p").join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    }
    files
}

/// The level of the table of `publish/levels.md`, from the adapter and the mode.
#[test]
fn mg_req_0911_level_stored_per_table() {
    let native = capabilities(Versioning::Native, true);
    let cases = [
        (&native, TableMode::Copy, TableLevel::A),
        (&native, TableMode::Connect, TableLevel::AExt),
        (
            &capabilities(Versioning::Files, false),
            TableMode::Copy,
            TableLevel::B,
        ),
        (
            &capabilities(Versioning::None, true),
            TableMode::Copy,
            TableLevel::CPlus,
        ),
        (
            &capabilities(Versioning::None, false),
            TableMode::Copy,
            TableLevel::C,
        ),
        (&native, TableMode::Live, TableLevel::F),
        (
            &capabilities(Versioning::None, false),
            TableMode::Live,
            TableLevel::F,
        ),
    ];
    for (capabilities, mode, level) in cases {
        assert_eq!(table_level(capabilities, mode), level, "{mode:?}");
    }
}

/// Stage 2 gives every gold model of the plan its level, and no intermediate model one.
#[test]
fn mg_req_0911_level_computed_at_stage_2() {
    let native = capabilities(Versioning::Native, true);
    let files = project();
    let parser = RealSqlParser::new();
    let ports = ReadPorts {
        files: &files,
        parser: &parser,
        python: None,
        database: None,
    };
    let read = read_project(&ports, Path::new("/p")).unwrap();
    let names = read
        .models
        .iter()
        .map(|model| model.options.name.clone())
        .collect();
    let request = PlanRequest::new("0.5.0", "prod", names);
    let plan = plan_project(&read, &request, &BTreeSet::new()).unwrap();
    let levels = plan_levels(&plan, &native);
    let expected: BTreeMap<String, TableLevel> = [
        ("gold.sales.orders".to_owned(), TableLevel::A),
        ("gold.sales.totals".to_owned(), TableLevel::A),
    ]
    .into();
    assert_eq!(levels, expected);
}

/// Stage 6 stores the level of each table in the manifest.
#[test]
fn mg_req_0911_level_stored_in_the_manifest() {
    let log = Log::default();
    let files = Files::new(&log);
    let store = catalog(&files);
    let (clock, random) = (clock(), SimRandom::new(7));
    let mut gold = Gold::new(&log);
    let mut live = entry("visits");
    live.engine = "postgres".to_owned();
    live.location = "postgres://db.example.com/shop".to_owned();
    live.row_count = None;
    live.live = true;
    let tables = vec![
        written("orders"),
        GoldTable {
            model: "visits".to_owned(),
            entry: live,
            write: None,
        },
    ];
    let levels: BTreeMap<String, TableLevel> = [
        ("orders".to_owned(), TableLevel::A),
        ("visits".to_owned(), TableLevel::F),
    ]
    .into();
    let stage6 = stage(&store, &levels, &clock, &random);
    let published = done(publish(&stage6, &mut gold, tables, &mut Checks::new(&log))).unwrap();
    let bytes = store.read_manifest(&published.manifest_id).unwrap();
    let manifest: mergus_contracts::generated::mergus_manifest_v1::MergusManifest =
        serde_json::from_slice(&bytes).unwrap();
    let stored: Vec<_> = manifest
        .tables
        .iter()
        .map(|table| (table.name.as_str(), table.level))
        .collect();
    assert_eq!(
        stored,
        [("orders", TableLevel::A), ("visits", TableLevel::F)]
    );
    let visits = &manifest.tables[1];
    assert_eq!(visits.pin.kind, PinKind::Live);
    assert_eq!(
        (visits.data_version.as_ref(), visits.data_token.as_ref()),
        (None, None)
    );
}

/// A table that stage 2 gave no level is refused before anything is written.
#[test]
fn mg_req_0911_table_without_level_refused() {
    let levels = BTreeMap::new();
    let (clock, random) = (clock(), SimRandom::new(7));
    let log = Log::default();
    let files = Files::new(&log);
    let store = catalog(&files);
    let mut gold = Gold::new(&log);
    let stage6 = stage(&store, &levels, &clock, &random);
    let error = publish(
        &stage6,
        &mut gold,
        vec![written("other")],
        &mut Checks::new(&log),
    )
    .unwrap_err();
    assert!(matches!(&error, PublishError::NoLevel { model } if model == "other"));
    assert!(log.entries().is_empty());
}

#[test]
fn mg_req_0522_guarantee_level_per_table() {
    let cases = [
        (TableLevel::A, Guarantee::Verified),
        (TableLevel::AExt, Guarantee::Verified),
        (TableLevel::B, Guarantee::Verified),
        (TableLevel::C, Guarantee::Correct),
        (TableLevel::CPlus, Guarantee::Correct),
        (TableLevel::F, Guarantee::Live),
    ];
    for (level, expected) in cases {
        let shown = guarantee(level);
        assert_eq!(shown, expected, "{level:?}");
        // A reason is given exactly when the guarantee is not Verified.
        assert_eq!(
            shown.reason().is_some(),
            expected != Guarantee::Verified,
            "{level:?}"
        );
    }
    assert_eq!(Guarantee::Verified.to_string(), "Verified");
    assert_eq!(Guarantee::Correct.to_string(), "Correct");
    assert_eq!(Guarantee::Live.to_string(), "Live");
}

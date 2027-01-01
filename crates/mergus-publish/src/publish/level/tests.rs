//! MG-REQ-0522: the line and the warning of the guarantee of a gold table.

use std::path::Path;

use mergus_contracts::generated::mergus_manifest_v1::TableLevel;
use mergus_ports::FileSystem as _;
use mergus_project::read_layout;
use mergus_sim::SimFileSystem;

use super::{GoldGuarantee, gold_guarantees};

#[test]
fn mg_req_0522_guarantee_line_and_warning() {
    let table =
        |level| GoldGuarantee::new("gold.web.visits", "code/models/gold/web/visits.sql", level);
    assert_eq!(
        table(TableLevel::A).line(),
        "guarantee gold.web.visits: Verified (level A)"
    );
    assert_eq!(table(TableLevel::A).warning(), None);
    let correct = "guarantee gold.web.visits: Correct (level C+): copy over an unversioned \
                   store: no rollback or per-version audit";
    assert_eq!(table(TableLevel::CPlus).line(), correct);
    let live = "guarantee gold.web.visits: Live (level F): live mode: no summaries";
    assert_eq!(table(TableLevel::F).line(), live);
    assert_eq!(
        table(TableLevel::AExt).line(),
        "guarantee gold.web.visits: Verified (level A-ext)"
    );

    let warning = table(TableLevel::F).warning().unwrap();
    assert_eq!(warning.code, "MG-0509");
    assert!(warning.warning);
    assert_eq!(warning.message, live);
    let location = warning.location.unwrap();
    assert_eq!(location.file, "code/models/gold/web/visits.sql");
    assert_eq!(location.line, Some(1));
}

/// Each table of gold has its guarantee, and no intermediate has one.
#[test]
fn mg_req_0522_1_every_table_of_gold_has_its_guarantee() {
    let (files, root) = (SimFileSystem::new(), Path::new("/shop"));
    let models = root.join("code/models");
    files.create_dir_all(&models).unwrap();
    for name in ["gold.a", "gold.b", "intermediate.c"] {
        let last = name.rsplit('.').next().unwrap();
        let text = format!(
            "pauta: 1\nname: {name}\ncode: {{duckdb: {last}.sql}}\ncolumns: {{id: int32}}\n"
        );
        let declaration = models.join(format!("{last}.model.yaml"));
        files.write(&declaration, text.as_bytes()).unwrap();
        let code = models.join(format!("{last}.sql"));
        files.write(&code, b"SELECT 1 AS id").unwrap();
    }
    let layout = read_layout(&files, root).unwrap();
    let lines = gold_guarantees(&layout)
        .iter()
        .map(GoldGuarantee::line)
        .collect::<Vec<_>>();
    assert_eq!(
        lines,
        [
            "guarantee gold.a: Verified (level A)",
            "guarantee gold.b: Verified (level A)"
        ]
    );
}

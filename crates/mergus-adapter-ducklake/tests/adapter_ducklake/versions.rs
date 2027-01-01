//! What the versions of a store say (MG-REQ-0552). Each test returns at once when the `ducklake`
//! extension is not cached and cannot be downloaded, except in CI.

use std::collections::BTreeSet;

use mergus_adapter::{StorageAdapter as _, WriteMode};
use mergus_adapter_ducklake::{Beside, DuckLakeAdapter, Publication};
use mergus_ports::{SqlText, Writer};

use crate::named::{row, store};
use crate::real::open;

/// The table of a gold model, and its name.
const GOLD: [&str; 2] = ["gold.shop.sales__0a1b2c3d", "gold.shop.sales"];

/// An adapter of a new store whose versions `writer` writes.
fn written_by(writer: Option<Writer>) -> Option<DuckLakeAdapter> {
    let mut catalog = store();
    catalog.writer = writer;
    open(&catalog)
}

/// `ana`, in the run `r1`.
fn ana() -> Option<Writer> {
    Some(Writer {
        who: "ana".to_owned(),
        run_id: "r1".to_owned(),
    })
}

/// Commits one row in each of `tables`; returns the number of the version.
fn commit(adapter: &mut DuckLakeAdapter, tables: &[&str]) -> i64 {
    for table in tables {
        adapter
            .write(table, WriteMode::Append, row(1, "secret"))
            .unwrap();
    }
    adapter.commit().unwrap().as_str().parse().unwrap()
}

#[test]
fn mg_req_0552_1_a_version_says_who_what_and_in_which_run() {
    let Some(mut adapter) = written_by(ana()) else {
        return;
    };
    commit(
        &mut adapter,
        &["raw.sales__changes", "raw.sales", "mergus.loads"],
    );
    commit(&mut adapter, &["raw.b", "raw.a"]);
    commit(&mut adapter, &["mergus.loads"]);
    let publication = |manifest_id: &str, after: Option<&str>| Beside {
        publication: Some(Publication {
            environment: "prod".to_owned(),
            manifest_id: manifest_id.to_owned(),
            document: "{}".to_owned(),
            after: after.map(str::to_owned),
        }),
        ..Beside::default()
    };
    adapter.beside(publication("m1", None));
    commit(&mut adapter, &[GOLD[0]]);
    adapter.withdraw("prod", "m1").unwrap();
    let names = [(GOLD[1], GOLD[0], "4")];
    adapter.session().name_tables(names).unwrap();

    let versions = adapter.session().versions().unwrap();
    let reasons: Vec<_> = versions.iter().filter_map(|it| it.reason.clone()).collect();
    assert_eq!(
        reasons,
        [
            "names",
            "publication",
            "publication",
            "record of loads",
            "load of raw.a, raw.b",
            "load of raw.sales",
        ]
    );
    let numbers: Vec<i64> = versions.iter().map(|it| it.number).collect();
    assert_eq!(numbers, [6, 5, 4, 3, 2, 1]);
    for version in &versions {
        assert_eq!(version.by.as_deref(), Some("ana"));
        assert_eq!(version.run_id.as_deref(), Some("r1"));
    }
    assert!(versions.windows(2).all(|pair| pair[0].at >= pair[1].at));
}

#[test]
fn mg_req_0552_2_a_version_of_another_program_says_no_run() {
    let Some(mut adapter) = written_by(None) else {
        return;
    };
    commit(&mut adapter, &["raw.sales"]);
    let session = adapter.session().clone();
    for statement in [
        "BEGIN",
        "CALL lake.set_commit_message('eve', 'mine', extra_info => '{\"run\": 3}')",
        "CREATE TABLE lake.main.notes AS SELECT 1 AS id",
        "COMMIT",
    ] {
        let statement = SqlText::external(statement);
        session.connection().execute(&statement, &[]).unwrap();
    }
    let said: Vec<_> = session
        .versions()
        .unwrap()
        .into_iter()
        .map(|it| (it.number, it.reason, it.by, it.run_id))
        .collect();
    let eve = Some("eve".to_owned());
    assert_eq!(said, [(2, None, eve, None), (1, None, None, None)]);
}

#[test]
fn mg_req_0552_2_the_versions_that_changed_a_table() {
    let Some(mut adapter) = written_by(ana()) else {
        return;
    };
    let first = commit(&mut adapter, &["raw.sales", GOLD[0]]);
    let second = commit(&mut adapter, &["raw.other"]);
    let third = commit(&mut adapter, &["raw.sales"]);
    let drop = SqlText::external("DROP TABLE lake.raw.sales");
    let session = adapter.session().clone();
    session.connection().execute(&drop, &[]).unwrap();
    let changes = session.changes().unwrap();
    let of = |table: &str| changes.get(table).cloned().unwrap_or_default();
    assert_eq!(of("raw.sales"), BTreeSet::from([first, third, third + 1]));
    assert_eq!(of("raw.other"), BTreeSet::from([second]));
    assert_eq!(of(GOLD[0]), BTreeSet::from([first]));
    assert_eq!(of("gold.shop"), BTreeSet::new());
}

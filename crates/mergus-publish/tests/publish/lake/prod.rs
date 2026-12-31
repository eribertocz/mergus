//! What an environment publishes of the tables of `prod` (MG-REQ-1202.1, MG-REQ-1209.1).

use std::collections::BTreeSet;

use mergus_cycle::{Run, publishes};
use mergus_ports::FileSystem;
use mergus_publish::move_names;

use super::{Computed, Lake, OWN, PROD, SHARED, orphans, published};
use crate::small_project::{end, fingerprint, read, work};
use crate::stores::own_store;

/// `a` has a column that is never null; `b` names rows of `a`.
const FILES: [(&str, &str); 4] = [
    (
        "code/models/gold/sales/a.model.yaml",
        "pauta: 1\nname: gold.sales.a\ncode: {duckdb: a.sql}\n\
         columns: {id: {type: int32, required: true}, at: date}\n",
    ),
    ("code/models/gold/sales/a.sql", ONE),
    (
        "code/models/gold/sales/b.model.yaml",
        "pauta: 1\nname: gold.sales.b\ncode: {duckdb: b.sql}\ncolumns: {id: int32, a_id: int32}\n",
    ),
    ("code/models/gold/sales/b.sql", "SELECT 10 AS id, 1 AS a_id"),
];
const ONE: &str = "SELECT 1 AS id, DATE '2026-01-01' AS at";
const TWO: &str = "SELECT 2 AS id, DATE '2026-01-02' AS at";

/// The project of `test`, whose models `prod` has published.
fn with_prod(test: &str) -> Option<Lake> {
    let mut lake = Lake::new(test, &FILES)?;
    lake.menura.0.push(orphans());
    lake.publish("prod1", PROD, &[]);
    Some(lake)
}

/// The days of `a` in the state of `environment`.
fn days(lake: &Lake, environment: &str) -> Vec<String> {
    let periods = lake.periods(environment, "gold.sales.a").into_iter();
    periods.map(|(day, _)| day).collect()
}

/// An environment with a store of its own copies the entries, reads them in the store of `prod` and
/// keeps the nullability they have there; a model it computed is read in its own, also by a
/// run that writes none.
#[test]
fn mg_req_1202_1_another_store_reads_the_tables_of_prod() {
    let Some(lake) = with_prod("copied") else {
        return;
    };
    let of_prod = ["gold.sales.a", "gold.sales.b"].map(|model| lake.entry(PROD, model));
    assert_eq!(lake.publish("dev1", OWN, &[]), ["orphans passed 0"]);
    assert_eq!(
        ["gold.sales.a", "gold.sales.b"].map(|model| lake.entry(OWN, model)),
        of_prod
    );
    assert_eq!(lake.never_null(OWN, "gold.sales.a"), ["id"]);
    assert_eq!(days(&lake, OWN), ["2026-01-01"]);
    let catalog = &lake.manifest(PROD).catalogs[0];
    assert!(catalog.data_path.is_some());
    assert!(lake.manifest(OWN).catalogs.contains(catalog));

    lake.write("code/models/gold/sales/a.sql", TWO);
    let recorded = lake.publish("dev2", OWN, &[]);
    assert_eq!(
        recorded,
        ["gold.sales.a not_null = \"id\" 0", "orphans failed 1"]
    );
    let own = lake.entry(OWN, "gold.sales.a");
    assert_ne!(own.location, of_prod[0].location);
    assert_eq!(lake.publish("dev3", OWN, &[]), ["orphans failed 1"]);
    let kept = lake.entry(OWN, "gold.sales.a");
    assert_eq!(
        (kept.location, kept.data_token),
        (own.location, own.data_token)
    );
    assert_eq!(days(&lake, OWN), ["2026-01-02"]);
    assert_eq!(lake.never_null(OWN, "gold.sales.a"), ["id"]);
    assert_eq!(lake.entry(OWN, "gold.sales.b"), of_prod[1]);
    assert_eq!(lake.entry(PROD, "gold.sales.a"), of_prod[0]);

    // A plan that leaves it out keeps it.
    lake.publish("dev4", OWN, &["gold.sales.b"]);
    assert_eq!(lake.entry(OWN, "gold.sales.a").physical, own.physical);
}

/// MG-REQ-0258.4: a copied table that the plan leaves out is the one of `prod` too.
#[test]
fn mg_req_1202_1_a_table_left_out_follows_prod() {
    let Some(lake) = with_prod("left-out") else {
        return;
    };
    mixed_runs_publish_in_the_store_of_prod_only(&lake);
    lake.publish("dev1", OWN, &[]);
    lake.write("code/models/gold/sales/a.sql", TWO);
    lake.publish("prod2", PROD, &[]);
    assert_eq!(
        lake.publish("dev2", OWN, &["gold.sales.b"]),
        ["orphans failed 1"]
    );
    assert_eq!(
        lake.names(OWN),
        ["gold.sales.a", "gold.sales.b"].map(published)
    );
    assert_eq!(
        lake.entry(OWN, "gold.sales.a"),
        lake.entry(PROD, "gold.sales.a")
    );
    assert_eq!(days(&lake, OWN), ["2026-01-02"]);
}

/// MG-REQ-1203.5: a run that reuses some gold models and computes others publishes only in the
/// store of `prod`; one of another environment that reuses them all publishes.
fn mixed_runs_publish_in_the_store_of_prod_only(lake: &Lake) {
    let every = read(&lake.files).configuration;
    let prod = lake.prod(OWN);
    let plan = |environment: &str| {
        let prod = prod.as_ref().filter(|_| environment != PROD);
        let read = lake.read(environment);
        lake.plan(&read, &BTreeSet::new(), (environment, &[]), prod)
    };
    let all = || [PROD, OWN, SHARED].map(|it| publishes(&every, it, &plan(it)));
    assert_eq!(all(), [true, true, true]);
    lake.write("code/models/gold/sales/a.sql", TWO);
    assert_eq!(all(), [true, false, true]);
    lake.write("code/models/gold/sales/a.sql", ONE);
}

/// MG-REQ-1209.1: an environment in the store of `prod` pins its tables at a snapshot of its own.
/// It did not test them, so a result of one of their models that waits for its tests goes on
/// waiting (MG-REQ-0803.3).
#[test]
fn mg_req_1209_1_the_same_store_keeps_the_tables_of_prod() {
    let Some(lake) = with_prod("reused") else {
        return;
    };
    let unproved = || Run::results(&lake.files, work()).unwrap().unproved;
    assert_eq!(unproved(), BTreeSet::new());
    let candidates = work().join("candidates");
    lake.files.remove_dir_all(&candidates).unwrap();
    // A run of `prod` that computes both and ends before its stage 6.
    let Computed { run, plan, .. } = lake.compute("prod2", PROD, &[]);
    end(run);
    let waits = BTreeSet::from([fingerprint(&plan, "gold.sales.a")]);
    assert_eq!(unproved(), waits);

    assert_eq!(lake.publish("dev1", SHARED, &[]), ["orphans passed 0"]);
    assert_eq!(unproved(), waits);
    for model in ["gold.sales.a", "gold.sales.b"] {
        let (now, of_prod) = (lake.entry(SHARED, model), lake.entry(PROD, model));
        assert_eq!(now.physical, of_prod.physical);
        assert_eq!(now.data_token, of_prod.data_token);
    }
    assert_eq!(lake.never_null(SHARED, "gold.sales.a"), ["id"]);
    // The names of the store are those of `prod`, which this environment does not move
    // (MG-REQ-0544.1).
    lake.write("code/models/gold/sales/a.sql", TWO);
    lake.publish("dev2", SHARED, &[]);
    assert_eq!(lake.named("gold.sales.a"), [1]);
    lake.publish("prod3", PROD, &[]);
    assert_eq!(lake.named("gold.sales.a"), [2]);
}

/// MG-REQ-0531.3: what `prod` computes takes the place of the result that another environment of
/// its store left, which leaves that of `prod` as it is.
#[test]
fn mg_req_0531_3_prod_replaces_the_intermediates_of_others() {
    let model = "pauta: 1\nname: intermediate.c\ncode: {duckdb: c.sql}\ncolumns: {id: int32}\n";
    let mut files = FILES.to_vec();
    files.extend([
        ("code/models/c.model.yaml", model),
        ("code/models/c.sql", "SELECT 1 AS id"),
    ]);
    let Some(mut lake) = Lake::new("intermediates", &files) else {
        return;
    };
    lake.menura.0.push(orphans());
    let stored = || lake.stored_by("intermediate.c");
    let of = |environment: &str, other: bool| vec![(environment.to_owned(), other)];
    lake.publish("dev1", SHARED, &[]);
    assert_eq!(stored(), of(SHARED, false));
    lake.publish("prod1", PROD, &[]);
    assert_eq!(stored(), of(PROD, false));
    lake.publish("dev2", SHARED, &[]);
    assert_eq!(stored(), of(PROD, true));
    // It is stored also when nothing of gold is new (MG-REQ-0757.4).
    let published = lake.manifest(PROD).manifest_id;
    lake.publish("prod2", PROD, &[]);
    assert_eq!(lake.manifest(PROD).manifest_id, published);
    assert_eq!(stored(), of(PROD, false));
}

/// MG-REQ-0544.1: the names go to the tables that a manifest pins in this store, and those that it
/// pins in another one move nothing.
#[test]
fn mg_req_0544_1_the_names_go_back_to_a_manifest() {
    let Some(lake) = with_prod("named-back") else {
        return;
    };
    let mut before = lake.manifest(PROD);
    lake.write("code/models/gold/sales/a.sql", TWO);
    lake.publish("prod2", PROD, &[]);
    assert_eq!(lake.named("gold.sales.a"), [2]);
    let store = own_store(&lake.read(PROD)).own.catalog;
    let mut elsewhere = before.clone();
    for table in &mut elsewhere.tables {
        table.location = "another store".to_owned();
    }
    move_names(&lake.database, &store, &elsewhere).unwrap();
    assert_eq!(lake.named("gold.sales.a"), [2]);
    before.tables.retain(|table| table.name.ends_with(".a"));
    move_names(&lake.database, &store, &before).unwrap();
    assert_eq!(lake.named("gold.sales.a"), [1]);
}

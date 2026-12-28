//! What an environment publishes of the tables of `prod` (MG-REQ-1202.1, MG-REQ-1209.1).

use std::collections::BTreeSet;

use mergus_cycle::{Run, publishes};
use mergus_ports::FileSystem;

use super::{Computed, Lake, OWN, PROD, SHARED, orphans, published};
use crate::small_project::{at, end, fingerprint, project, read, root};

/// `a` has a column that is never null; `b` names rows of `a`.
const FILES: [(&str, &str); 3] = [
    ("models/gold/sales/a.sql", ONE),
    ("models/gold/sales/b.sql", "SELECT 10 AS id, 1 AS a_id"),
    (
        "models/gold/sales/mergus.toml",
        "[a]\nchecks = { not_null = [\"id\"] }\npartition_by = \"date_trunc('day', at)\"\n",
    ),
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
    let periods = lake.periods(environment, "a").into_iter();
    periods.map(|(day, _)| day).collect()
}

/// An environment with a gold of its own copies the entries, reads them in the gold of `prod` and
/// keeps the nullability they have there; a model it computed is read in its own gold, also by a
/// run that writes none.
#[test]
fn mg_req_1202_1_another_gold_reads_the_tables_of_prod() {
    let Some(lake) = with_prod("copied") else {
        return;
    };
    let of_prod = ["a", "b"].map(|model| lake.entry(PROD, model));
    assert_eq!(lake.publish("dev1", OWN, &[]), ["orphans passed 0"]);
    assert_eq!(["a", "b"].map(|model| lake.entry(OWN, model)), of_prod);
    assert_eq!(lake.never_null(OWN, "a"), ["id"]);
    assert_eq!(days(&lake, OWN), ["2026-01-01"]);
    let catalog = &lake.manifest(PROD).catalogs[0];
    assert!(catalog.data_path.is_some());
    assert!(lake.manifest(OWN).catalogs.contains(catalog));

    lake.write("models/gold/sales/a.sql", TWO);
    let recorded = lake.publish("dev2", OWN, &[]);
    assert_eq!(recorded, ["a not_null = \"id\" 0", "orphans failed 1"]);
    let own = lake.entry(OWN, "a");
    assert_ne!(own.location, of_prod[0].location);
    assert_eq!(lake.publish("dev3", OWN, &[]), ["orphans failed 1"]);
    let kept = lake.entry(OWN, "a");
    assert_eq!(
        (kept.location, kept.data_token),
        (own.location, own.data_token)
    );
    assert_eq!(days(&lake, OWN), ["2026-01-02"]);
    assert_eq!(lake.never_null(OWN, "a"), ["id"]);
    assert_eq!(lake.entry(OWN, "b"), of_prod[1]);
    assert_eq!(lake.entry(PROD, "a"), of_prod[0]);

    // A plan that leaves it out keeps it.
    lake.publish("dev4", OWN, &["b"]);
    assert_eq!(lake.entry(OWN, "a").physical, own.physical);
}

/// MG-REQ-0258.4: a copied table that the plan leaves out is the one of `prod` too.
#[test]
fn mg_req_1202_1_a_table_left_out_follows_prod() {
    let Some(lake) = with_prod("left-out") else {
        return;
    };
    mixed_runs_publish_in_the_gold_of_prod_only(&lake);
    lake.publish("dev1", OWN, &[]);
    lake.write("models/gold/sales/a.sql", TWO);
    lake.publish("prod2", PROD, &[]);
    assert_eq!(lake.publish("dev2", OWN, &["b"]), ["orphans failed 1"]);
    assert_eq!(lake.names(OWN), ["a", "b"].map(published));
    assert_eq!(lake.entry(OWN, "a"), lake.entry(PROD, "a"));
    assert_eq!(days(&lake, OWN), ["2026-01-02"]);
}

/// MG-REQ-1203.5: a run that reuses some gold models and computes others publishes only in the
/// gold of `prod`; one of another environment that reuses them all publishes.
fn mixed_runs_publish_in_the_gold_of_prod_only(lake: &Lake) {
    let every = read(&lake.files).configuration;
    let prod = lake.prod(OWN);
    let plan = |environment: &str| {
        let prod = prod.as_ref().filter(|_| environment != PROD);
        let read = lake.read(environment);
        lake.plan(&read, &BTreeSet::new(), (environment, &[]), prod)
    };
    let all = || [PROD, OWN, SHARED].map(|it| publishes(&every, it, &plan(it)));
    assert_eq!(all(), [true, true, true]);
    lake.write("models/gold/sales/a.sql", TWO);
    assert_eq!(all(), [true, false, true]);
    assert!(!publishes(&every, "dev-unknown/", &plan(PROD)));
    lake.write("models/gold/sales/a.sql", ONE);
    // Without a gold.
    let files = project(&[("project.toml", "name = \"shop\"\n")]);
    assert!(!publishes(&read(&files).configuration, PROD, &plan(PROD)));
}

/// MG-REQ-1209.1: an environment in the gold of `prod` pins its tables at a snapshot of its own.
/// It did not test them, so a result of one of their models that waits for its tests goes on
/// waiting (MG-REQ-0803.3).
#[test]
fn mg_req_1209_1_the_same_gold_keeps_the_tables_of_prod() {
    let Some(lake) = with_prod("reused") else {
        return;
    };
    let unproved = || Run::results(&lake.files, root()).unwrap().unproved;
    assert_eq!(unproved(), BTreeSet::new());
    let work = at(".mergus/work/candidates");
    lake.files.remove_dir_all(&work).unwrap();
    // A run of `prod` that computes both and ends before its stage 6.
    let Computed { run, plan, .. } = lake.compute("prod2", PROD, &[]);
    end(run);
    let waits = BTreeSet::from([fingerprint(&plan, "a")]);
    assert_eq!(unproved(), waits);

    assert_eq!(lake.publish("dev1", SHARED, &[]), ["orphans passed 0"]);
    assert_eq!(unproved(), waits);
    for model in ["a", "b"] {
        let (now, of_prod) = (lake.entry(SHARED, model), lake.entry(PROD, model));
        assert_eq!(now.physical, of_prod.physical);
        assert_eq!(now.data_token, of_prod.data_token);
    }
    assert_eq!(lake.never_null(SHARED, "a"), ["id"]);
}

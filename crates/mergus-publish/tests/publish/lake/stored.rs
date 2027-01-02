//! What a store holds of the results of its models, and whose they are (MG-REQ-0531).

use std::sync::Arc;

use mergus_adapter::VersionRef;
use mergus_adapter_ducklake::DuckLakeAdapter;
use mergus_contracts::generated::mergus_manifest_v1::TableLineage;
use mergus_ports::real::RealClock;
use mergus_publish::PublicationStore;

use super::{Lake, OWN, PROD, SHARED};
use crate::stores::own_store;

/// The intermediate `c` and the gold models `a` and `b`, none of which reads another.
const FILES: [(&str, &str); 6] = [
    (
        "code/models/c.model.yaml",
        "pauta: 1\nname: intermediate.c\ncode: {duckdb: c.sql}\ncolumns: {id: int32}\n",
    ),
    ("code/models/c.sql", "SELECT 1 AS id"),
    (
        "code/models/gold/sales/a.model.yaml",
        "pauta: 1\nname: gold.sales.a\ncode: {duckdb: a.sql}\ncolumns: {id: int32, at: date}\n",
    ),
    (
        "code/models/gold/sales/a.sql",
        "SELECT 1 AS id, DATE '2026-01-01' AS at",
    ),
    (
        "code/models/gold/sales/b.model.yaml",
        "pauta: 1\nname: gold.sales.b\ncode: {duckdb: b.sql}\ncolumns: {id: int32}\n",
    ),
    ("code/models/gold/sales/b.sql", "SELECT 10 AS id"),
];
const C: &str = "intermediate.c";
const A: &str = "gold.sales.a";

/// The one result of `environment`, which is `other` when it was made of other data.
fn of(environment: &str, other: bool) -> Vec<(String, bool)> {
    vec![(environment.to_owned(), other)]
}

/// What `prod` computes takes the place of the result that another environment of its store left,
/// which leaves that of `prod` as it is.
#[test]
fn mg_req_0531_3_prod_replaces_the_intermediates_of_others() {
    let Some(lake) = Lake::new("intermediates", &FILES) else {
        return;
    };
    lake.publish("dev1", SHARED, &[]);
    assert_eq!(lake.stored_by(C), of(SHARED, false));
    lake.publish("prod1", PROD, &[]);
    assert_eq!(lake.stored_by(C), of(PROD, false));
    lake.publish("dev2", SHARED, &[]);
    assert_eq!(lake.stored_by(C), of(PROD, true));
    // It is stored also when nothing of gold is new (MG-REQ-0757.4).
    let published = lake.manifest(PROD).manifest_id;
    lake.publish("prod2", PROD, &[]);
    assert_eq!(lake.manifest(PROD).manifest_id, published);
    assert_eq!(lake.stored_by(C), of(PROD, false));
}

/// The store says what the declaration of each result promised when it was made, which the next
/// change of it is compared with.
#[test]
fn mg_req_0668_the_store_says_what_each_table_promised() {
    let Some(lake) = Lake::new("shapes", &FILES) else {
        return;
    };
    lake.publish("prod1", PROD, &[]);
    let read = lake.read(PROD);
    for model in [A, C] {
        let shape = read.declaration(model).unwrap().shape().to_text();
        assert!(shape.contains("int32"), "{shape}");
        assert_eq!(lake.shapes(model), [shape], "{model}");
    }
}

/// The manifest says how far the lineage of each table can be trusted, and a table that another
/// environment takes from `prod` goes on saying what it was published with.
#[test]
fn mg_req_1129_5_the_manifest_says_what_each_table_was_published_with() {
    let Some(lake) = Lake::new("trusted", &FILES) else {
        return;
    };
    lake.publish("prod1", PROD, &[]);
    let said = lake.entry(PROD, A);
    assert_eq!(said.lineage, Some(TableLineage::None));
    let cause = said.lineage_cause.unwrap();
    assert!(cause.contains("line 2"), "{cause}");
    lake.write(FILES[2].0, &["# Ours\n", FILES[2].1].concat());
    lake.publish("dev1", OWN, &[]);
    assert_eq!(lake.entry(OWN, A).lineage_cause, Some(cause));
}

/// The view of a model that is not stored has its name in the store, which an environment that
/// shares the store of `prod` leaves as it is.
#[test]
fn mg_req_0640_2_the_name_of_a_view_is_the_one_of_prod() {
    let Some(lake) = Lake::new("views", &FILES) else {
        return;
    };
    let (declaration, code) = ("code/models/c.model.yaml", "code/models/c.sql");
    lake.write(declaration, &[FILES[0].1, "stored: false\n"].concat());
    lake.publish("prod1", PROD, &[]);
    assert_eq!(lake.named(C), [1]);
    lake.write(code, "SELECT 2 AS id");
    lake.publish("dev1", SHARED, &[]);
    assert_eq!(lake.named(C), [1]);
    lake.publish("prod2", PROD, &[]);
    assert_eq!(lake.named(C), [2]);
}

/// Any program finds an intermediate by the name of its model, with the rows of its last result,
/// whether the store keeps them or computes them, and whether or not the run publishes.
#[test]
fn mg_req_0544_1_the_name_of_an_intermediate_is_that_of_its_last_result() {
    let Some(lake) = Lake::new("intermediate-names", &FILES) else {
        return;
    };
    let results = [
        "SELECT 1 AS id",
        "SELECT 2 AS id",
        "SELECT 3 AS id",
        "SELECT 4 AS id",
        "SELECT 5 AS id",
    ];
    for (id, stored, rows, publishes) in [
        ("stored", true, 1, true),
        ("other-rows", true, 2, true),
        ("view", false, 3, true),
        ("stored-again", true, 4, true),
        ("former", false, 3, true),
        ("former-alone", true, 4, false),
        ("other-rows-alone", true, 5, false),
        ("view-alone", false, 1, false),
        ("stored-alone", true, 5, false),
    ] {
        let declaration = format!("{}stored: {stored}\n", FILES[0].1);
        lake.write("code/models/c.model.yaml", &declaration);
        lake.write("code/models/c.sql", results[rows - 1]);
        if publishes {
            lake.publish(id, PROD, &[]);
        } else {
            lake.store(id, PROD, C, false);
        }
        assert_eq!(lake.named(C), [i32::try_from(rows).unwrap()], "{id}");
    }
    // An environment that shares the store leaves the name as it is.
    lake.write("code/models/c.sql", "SELECT 6 AS id");
    lake.publish("shared", SHARED, &[]);
    lake.store("shared-alone", SHARED, C, false);
    assert_eq!(lake.named(C), [5]);
}

/// Nothing but Mergus gives the rows of Python that is not stored: the name of what was before goes
/// away. A run that changes another model leaves it.
#[test]
fn mg_req_0544_1_python_that_is_not_stored_has_no_name() {
    let Some(lake) = Lake::new("names-of-python", &FILES) else {
        return;
    };
    for (kept, publishes) in [("python", true), ("python-alone", false)] {
        let stored = FILES[0].1;
        lake.write("code/models/c.model.yaml", stored);
        lake.publish(&format!("before-{kept}"), PROD, &[]);
        let other = [FILES[2].1, "\ndescription: ", kept, "\n"].concat();
        lake.write(FILES[2].0, &other);
        lake.publish(&format!("again-{kept}"), PROD, &[]);
        assert_eq!(lake.named(C), [1], "{kept}");
        let python = [
            &stored.replace("duckdb: c.sql", "python: c.py"),
            "stored: false\n",
        ];
        lake.remove("code/models/c.sql");
        lake.write("code/models/c.py", "def model():\n    return None\n");
        lake.write("code/models/c.model.yaml", &python.concat());
        if publishes {
            lake.publish(kept, SHARED, &[]);
            assert_eq!(lake.named(C), [1], "{kept}");
            lake.publish(kept, PROD, &[]);
        } else {
            lake.store(kept, PROD, C, false);
        }
        assert_eq!(lake.named_by(PROD, C), None, "{kept}");
        lake.remove("code/models/c.py");
        lake.write("code/models/c.sql", FILES[1].1);
    }
}

/// A view goes away with the table that it reads: an environment that reads it from `prod` again has
/// not its rows in the store of its own, and the name would give a former result.
#[test]
fn mg_req_0544_1_a_view_that_the_store_cannot_compute_has_no_name() {
    let Some(lake) = Lake::new("names-beside", &FILES) else {
        return;
    };
    let c = "pauta: 1\nname: intermediate.c\ninputs: {b: gold.sales.b}\n\
             code: {duckdb: c.sql}\ncolumns: {id: int32}\nstored: false\n";
    lake.write("code/models/c.model.yaml", c);
    lake.write("code/models/c.sql", "SELECT id FROM b");
    lake.publish("prod1", PROD, &[]);
    assert_eq!(lake.named(C), [10]);
    lake.write("code/models/gold/sales/b.sql", "SELECT 11 AS id");
    lake.publish("dev1", OWN, &[]);
    assert_eq!(lake.named_by(OWN, C), Some(vec![11]));
    lake.write("code/models/gold/sales/b.sql", FILES[5].1);
    lake.publish("dev2", OWN, &[]);
    assert_eq!(lake.named_by(OWN, C), None);
    lake.publish("dev3", OWN, &[]);
    assert_eq!(lake.named(C), [10]);
}

/// A view reads the loaded tables of its store and the views before it: whoever reads it finds the
/// rows that they have now.
#[test]
fn mg_req_0640_2_a_view_reads_what_its_store_holds() {
    let Some(lake) = Lake::new("views-of", &FILES) else {
        return;
    };
    lake.publish("prod1", PROD, &[]);
    lake.load();
    lake.write(
        "code/sources/erp.toml",
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"erp.duckdb\"\n\n[tables.o]\nkey = \"id\"\n",
    );
    lake.write(
        "code/sources/o.model.yaml",
        "pauta: 1\nname: raw.o\nexternal: true\ncolumns: {id: int32}\n",
    );
    for (name, reads) in [("first", "raw.o"), ("second", "intermediate.first")] {
        let declaration = format!(
            "pauta: 1\nname: intermediate.{name}\ninputs: {{o: {reads}}}\n\
             code: {{duckdb: {name}.sql}}\ncolumns: {{id: int32}}\nstored: false\n"
        );
        lake.write(&format!("code/models/{name}.model.yaml"), &declaration);
        lake.write(&format!("code/models/{name}.sql"), "SELECT id FROM o");
    }
    // One of gold beside them, which reads a table that the same run publishes.
    lake.write(
        "code/models/gold/sales/top.model.yaml",
        "pauta: 1\nname: gold.sales.top\ninputs: {b: gold.sales.b, o: intermediate.second}\n\
         code: {duckdb: top.sql}\ncolumns: {id: int32}\nstored: false\n",
    );
    let top = "SELECT b.id + o.id AS id FROM b CROSS JOIN o";
    lake.write("code/models/gold/sales/top.sql", top);
    lake.publish("prod2", PROD, &[]);
    for name in ["intermediate.first", "intermediate.second"] {
        assert_eq!(lake.named(name), [7], "{name}");
    }
    assert_eq!(lake.named("gold.sales.top"), [17]);
}

/// A run that publishes nothing stores its intermediates by the same rules, unless it is cancelled.
#[test]
fn mg_req_0531_3_a_run_without_a_publication_stores_its_intermediates() {
    let Some(lake) = Lake::new("only-intermediates", &FILES) else {
        return;
    };
    lake.store("dev1", SHARED, C, false);
    assert_eq!(lake.stored_by(C), of(SHARED, false));
    lake.store("dev2", SHARED, C, true);
    assert_eq!(lake.stored_by(C), of(SHARED, true));
    // An environment replaces its own.
    lake.store("dev3", SHARED, C, false);
    assert_eq!(lake.stored_by(C), of(SHARED, false));
    lake.store("prod1", PROD, C, false);
    assert_eq!(lake.stored_by(C), of(PROD, false));
    lake.store("dev4", SHARED, C, false);
    assert_eq!(lake.stored_by(C), of(PROD, true));
}

/// Nor does it change the name of a view of `prod`, which only `prod` gives.
#[test]
fn mg_req_0640_2_a_run_without_a_publication_names_the_view_of_prod() {
    let Some(lake) = Lake::new("only-views", &FILES) else {
        return;
    };
    let declaration = [FILES[0].1, "stored: false\n"].concat();
    lake.write("code/models/c.model.yaml", &declaration);
    lake.store("prod1", PROD, C, false);
    assert_eq!(lake.named(C), [1]);
    lake.write("code/models/c.sql", "SELECT 2 AS id");
    lake.store("dev1", SHARED, C, false);
    assert_eq!(lake.named(C), [1]);
    lake.store("prod2", PROD, C, false);
    assert_eq!(lake.named(C), [2]);
}

/// A gold table that the run keeps, whose rows in the store are of another result, is written back
/// by its own environment only.
#[test]
fn mg_req_0906_4_a_kept_table_with_other_rows_is_written_back() {
    let Some(lake) = Lake::new("written-back", &FILES) else {
        return;
    };
    let b = "code/models/gold/sales/b.sql";
    lake.publish("prod1", PROD, &[]);
    assert_eq!(lake.stored_by(A), of(PROD, false));
    lake.write(b, "SELECT 11 AS id");
    lake.publish("dev1", SHARED, &[]);
    assert_eq!(lake.stored_by(A), of(PROD, true));
    lake.publish("prod2", PROD, &[]);
    assert_eq!(lake.stored_by(A), of(PROD, false));
}

/// The store says whether a table changed between two versions, and forgets a publication that is
/// withdrawn.
#[test]
fn mg_req_0906_4_the_store_tells_and_withdraws_a_publication() {
    let Some(lake) = Lake::new("withdrawn", &FILES) else {
        return;
    };
    lake.publish("prod1", PROD, &[]);
    let catalog = own_store(&lake.read(PROD)).own.catalog;
    let clock = Arc::new(RealClock::new());
    let mut adapter = DuckLakeAdapter::open(&lake.database, &catalog, clock).unwrap();
    let entry = lake.entry(PROD, A);
    let at = VersionRef::new(entry.data_version.unwrap());
    let store: &mut dyn PublicationStore = &mut adapter;
    let same = |since: &VersionRef| store.unchanged_since(&entry.physical, since, &at);
    assert!(same(&at).unwrap());
    assert!(!same(&VersionRef::new("0")).unwrap());
    let id = lake.manifest(PROD).manifest_id;
    assert_eq!(store.left(PROD).unwrap().unwrap().manifest_id, id);
    store.withdraw(PROD, &id).unwrap();
    assert!(store.left(PROD).unwrap().is_none());
}

//! What writes the store and operations: one catalog for every schema, and one history apart.

use std::path::Path;

use mergus_catalog::CatalogStore;
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Database, DatabaseLocation, Environment, Extension, FileSystem, quote_literal, quote_qualified,
    sql,
};
use mergus_publish::{Taker, acquire};

use super::{PRIVATE, Reader, add, done, files, holds, opening, refused, shop, told};
use crate::new_rows_run::{can_publish, gold_orders, in_shop};
use crate::support::{declare, operations_of, published_in, work_of, write};
use mergus_sim::WrittenModel;

/// MG-REQ-0532: raw, the stored intermediates, gold and the marks of the loads are schemas of one
/// catalog, in one file; the keys of the former kinds are refused.
#[test]
fn mg_req_0532_one_store_in_one_kind_of_catalog() {
    if !can_publish() {
        return;
    }
    let root = shop("one-store-kind", "");
    done(&root, &["run"]);
    let catalogs: Vec<_> = files(&root)
        .into_keys()
        .filter(|name| name.ends_with(".sqlite") || name.ends_with(".ducklake"))
        .collect();
    assert_eq!(
        catalogs,
        [
            "mergus/operations/operations.sqlite",
            "warehouse/catalog.sqlite"
        ]
    );
    let mut reader = Reader::open(&opening(&root)).unwrap();
    let tables = reader.tables().unwrap();
    for schema in ["raw", "intermediate", "gold", "mergus"] {
        let of = |name: &String| name.starts_with(&format!("{schema}."));
        assert!(tables.keys().any(of), "no `{schema}`: {tables:?}");
    }

    for former in ["raw", "gold", "ops"] {
        let root = shop(&format!("one-store-former-{former}"), "");
        add(&root, &format!("[{former}]\nlocation = \"lake\"\n"));
        let errors = refused(&root, &["validate"]);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].1.contains(former), "{errors:?}");
    }
}

/// Makes `table` in the store of `root`, as a person does with another program.
fn a_person_makes(root: &Path, table: &[&str]) {
    let writing: Vec<_> = opening(root)
        .iter()
        .map(|line| line.replace("READ_ONLY, ", ""))
        .collect();
    let mut person = Reader::open(&writing).unwrap();
    let table = quote_qualified(table);
    let make = sql!(
        "CREATE TABLE {table} AS SELECT 7 AS month, 100 AS amount",
        table
    );
    person.0.execute(&make, &[]).unwrap();
}

/// Checks that `table` has the row that [`a_person_makes`] gave it.
fn assert_kept(root: &Path, table: &[&str]) {
    let mut reader = Reader::open(&opening(root)).unwrap();
    let of = quote_qualified(table);
    let kept = reader.rows(sql!("SELECT month, amount FROM {of}", of).as_str());
    assert_eq!(
        kept.unwrap(),
        [("7".to_owned(), "100".to_owned())],
        "{table:?}"
    );
}

// size: one table of a person, over what Mergus does near it
/// MG-REQ-0532.5: a table that a person made in the store is left as it is.
#[test]
fn mg_req_0532_5_a_table_of_a_person_is_not_touched() {
    if !can_publish() {
        return;
    }
    let root = shop("one-store-person", "");
    done(&root, &["run"]);
    let targets = ["store", "gold", "targets"];
    a_person_makes(&root, &targets);
    in_shop(&root, &["INSERT INTO orders VALUES (900, 1, 'new')"]);
    done(&root, &["run"]);
    assert_kept(&root, &targets);
    // Its name is refused to a model and to a source, and it keeps its rows.
    let (id, stg, seed) = (
        ["order_id: int64"],
        "intermediate.stg_orders",
        "raw.seed__notes",
    );
    let second = "SELECT order_id FROM stg_orders";
    let notes = "SELECT order_id FROM seed__notes";
    for (schema, name, tables, code) in [
        (
            "gold",
            "sales.second",
            [WrittenModel::sql("gold.sales.second", &[stg], &id, second)].as_slice(),
            // A person may accept that a model takes it (MG-REQ-0668).
            "MG-0661",
        ),
        (
            "raw",
            "seed__notes",
            &[
                WrittenModel::external(seed, &id),
                WrittenModel::sql("intermediate.reads_notes", &[seed], &id, notes),
            ],
            "MG-0517",
        ),
    ] {
        a_person_makes(&root, &["store", schema, name]);
        declare(&root, tables);
        if schema == "raw" {
            write(&root.join("code/seeds/notes.csv"), "order_id\n1\n");
            add(
                &root,
                "[seeds.notes]\ncolumns = { order_id = \"BIGINT\" }\n",
            );
        }
        let errors = refused(&root, &["run"]);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].0, code, "{errors:?}");
        let refused_name = format!("{schema}.{name}");
        assert!(errors[0].1.contains(&refused_name), "{errors:?}");
        assert_kept(&root, &["store", schema, name]);
        for (file, _) in tables.iter().flat_map(WrittenModel::files) {
            RealFileSystem.remove_file(&root.join(file)).unwrap();
        }
    }
}

/// MG-REQ-0532.4: a run that finds the environment taken says so before it touches the catalog,
/// which the run that holds it may be writing at that moment.
#[test]
fn mg_req_0532_4_a_run_never_opens_the_catalog_of_one_that_publishes() {
    if !can_publish() {
        return;
    }
    let root = shop("one-store-held", "");
    done(&root, &["run"]);
    // The run under way: it holds the lease, and a transaction that writes the catalog.
    let clock = RealClock::new();
    let catalog = CatalogStore::local(&RealFileSystem, &published_in(&root));
    let taker = Taker {
        run_id: "00000000000000000000000000000001".to_owned(),
        command: "run".to_owned(),
        host: "another".to_owned(),
        project: root.clone(),
        work: work_of(&root),
        pid: 1,
    };
    let seen: &dyn FileSystem = &RealFileSystem;
    let held = acquire(catalog, (seen, &|_: &str| false), &clock, "prod", taker).unwrap();
    let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap());
    let mut writer = database.connect(&DatabaseLocation::InMemory).unwrap();
    writer.load_extension(Extension::Sqlite).unwrap();
    let file = root.join("warehouse/catalog.sqlite").display().to_string();
    for statement in [
        sql!(
            "ATTACH {file} AS held (TYPE sqlite)",
            file = quote_literal(&file)
        ),
        sql!("BEGIN TRANSACTION"),
        sql!("CREATE TABLE held.under_way (id BIGINT)"),
    ] {
        writer.execute(&statement, &[]).unwrap();
    }

    in_shop(&root, &["INSERT INTO orders VALUES (900, 1, 'new')"]);
    let errors = refused(&root, &["run"]);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].0, "MG-0713", "{errors:?}");

    writer.execute(&sql!("ROLLBACK"), &[]).unwrap();
    drop(writer);
    held.release().unwrap();
    done(&root, &["run"]);
}

/// MG-REQ-0536: operations is one file of the project, holds no row of the company, and once it
/// is lost the store still opens and the loads go on from the mark that raw holds.
#[test]
fn mg_req_0536_operations_apart_and_expendable() {
    if !can_publish() {
        return;
    }
    let root = shop("one-store-operations", "");
    let source = "key = \"order_id\"\nincremental = \"order_id\"\ndeletes = \"none\"\n";
    crate::new_rows_run::shop_source(&root, source);
    let gold = gold_orders("SELECT order_id, amount FROM stg_orders").with("key: [order_id]");
    declare(&root, &[gold]);
    done(&root, &["run"]);
    let operations = root.join("mergus/operations");
    assert!(!holds(&files(&operations), PRIVATE));
    let mut store = operations_of(&root);
    let runs = sql!("SELECT count(*)::VARCHAR FROM operations.runs");
    let count = |session: &mut Box<dyn mergus_ports::DatabaseConnection>| {
        use arrow::array::AsArray as _;
        let rows = session.query_arrow(&runs, &[]).unwrap();
        rows[0].column(0).as_string::<i32>().value(0).to_owned()
    };
    assert_eq!(count(&mut store), "1");
    drop(store);

    RealFileSystem.remove_dir_all(&operations).unwrap();
    in_shop(&root, &["INSERT INTO orders VALUES (900, 1, 'new')"]);
    let events = done(&root, &["run"]);
    assert_eq!(told(&events, "error"), []);
    assert_eq!(count(&mut operations_of(&root)), "1");
    let mut reader = Reader::open(&opening(&root)).unwrap();
    let loads = "SELECT watermark_before, watermark_after FROM store.mergus.loads \
                 WHERE connection = 'shop' ORDER BY started_at DESC LIMIT 1";
    let last = reader.rows(loads).unwrap();
    assert_eq!(last, [("200".to_owned(), "900".to_owned())]);
}

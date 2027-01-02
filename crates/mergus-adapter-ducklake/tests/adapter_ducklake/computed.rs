//! What the store computes each time it is read (MG-REQ-0640.2), and the names that a commit takes
//! from a person (MG-REQ-0668), on a real store.

use std::collections::BTreeSet;

use arrow::array::AsArray as _;
use arrow::datatypes::Int64Type;
use mergus_adapter::{StorageAdapter as _, WriteMode};
use mergus_adapter_ducklake::{
    Beside, DuckLakeAdapter, IntermediateTables, StoreView, StoredRow, qualified_table,
};
use mergus_ports::{SqlText, Timestamp, Writer, sql};

use crate::named::{row, store};
use crate::real::open;

/// The row of the result `physical` of `model`, of the definition of its name.
fn stored(physical: &str, model: &str) -> StoredRow {
    StoredRow {
        physical: physical.to_owned(),
        model: model.to_owned(),
        fingerprint: "print".to_owned(),
        environment: "prod".to_owned(),
        written_at: Timestamp::from_unix_nanos(1_000),
        shape: "the shape".to_owned(),
    }
}

/// The view `table` of `query`, which reads `reads`.
fn view(table: &str, query: SqlText, reads: &str) -> StoreView {
    StoreView {
        table: table.to_owned(),
        query,
        reads: BTreeSet::from([reads.to_owned()]),
    }
}

/// Commits `views` and `rows` in `adapter`, taking the names `takes`.
fn commit(
    adapter: &mut DuckLakeAdapter,
    (views, stored): (Vec<StoreView>, Vec<StoredRow>),
    takes: &[&str],
) -> Result<(), mergus_adapter::AdapterError> {
    adapter.beside(Beside {
        stored,
        replaces_others: true,
        views,
        takes: takes.iter().map(|name| (*name).to_owned()).collect(),
        ..Beside::default()
    });
    adapter.commit().map(|_| ())
}

/// The ids that `table` gives in the store of `adapter`, in order; `None` without it.
fn ids(adapter: &DuckLakeAdapter, table: &str) -> Option<Vec<i64>> {
    let session = adapter.session();
    let table = qualified_table(session.alias(), table);
    let query = sql!(
        "SELECT CAST(id AS BIGINT) AS id FROM {table} ORDER BY id",
        table
    );
    let rows = session.connection().query_arrow(&query, &[]).ok()?;
    let ids = rows.iter().flat_map(|batch| {
        let ids = batch.column(0).as_primitive::<Int64Type>();
        ids.values().to_vec()
    });
    Some(ids.collect())
}

/// Runs `statement` in the store of `adapter`, as a person does.
fn person(adapter: &DuckLakeAdapter, statement: &SqlText) {
    let mut connection = adapter.session().connection();
    connection.execute(statement, &[]).unwrap();
}

// size: one store: two views, more rows, a table in the place of one and back
#[test]
fn mg_req_0640_2_a_view_has_the_rows_of_what_it_reads() {
    let Some(mut adapter) = open(&store()) else {
        return;
    };
    let (one, two) = ("intermediate.one__0a1b", "intermediate.two__0a1b");
    adapter
        .write("raw.orders", WriteMode::Append, row(1, "a"))
        .unwrap();
    // The second reads the first, and is given before it.
    let views = || {
        vec![
            view(
                two,
                sql!("SELECT id + 10 AS id FROM intermediate.one__0a1b"),
                one,
            ),
            view(one, sql!("SELECT id FROM raw.orders"), "raw.orders"),
        ]
    };
    let rows = [
        ("one__0a1b", "intermediate.one"),
        ("two__0a1b", "intermediate.two"),
    ];
    let rows = || rows.map(|(table, model)| stored(table, model)).to_vec();
    commit(&mut adapter, (views(), rows()), &[]).unwrap();
    assert_eq!(ids(&adapter, two), Some(vec![11]));
    let tables = IntermediateTables::on(adapter.session().clone());
    assert_eq!(tables.rows().unwrap(), rows());
    assert!(tables.has_name(two).unwrap() && !tables.has_name("raw.orders").unwrap());

    // Its rows are those of now, and its definition did not change since.
    let made = adapter.latest().unwrap().unwrap();
    adapter
        .write("raw.orders", WriteMode::Append, row(2, "a"))
        .unwrap();
    let next = adapter.commit().unwrap();
    assert_eq!(ids(&adapter, two), Some(vec![11, 12]));
    assert!(adapter.unchanged_since(two, &made, &next).unwrap());

    // A table takes its place, and a view that of the table; rows given for a view are left out.
    adapter.write(one, WriteMode::Replace, row(7, "a")).unwrap();
    let only = || vec![stored("one__0a1b", "intermediate.one")];
    commit(&mut adapter, (Vec::new(), only()), &[]).unwrap();
    assert!(!tables.has_name(one).unwrap());
    assert_eq!(ids(&adapter, two), Some(vec![17]));
    adapter.write(one, WriteMode::Replace, row(8, "a")).unwrap();
    let first = views().pop().unwrap();
    commit(&mut adapter, (vec![first], only()), &[]).unwrap();
    assert!(tables.has_name(one).unwrap());
    assert_eq!(ids(&adapter, two), Some(vec![11, 12]));
}

/// The name that another environment gave to a view goes on with the rows of now: the commit that
/// makes the view again, though it was given rows for it too, writes no table of it.
#[test]
fn mg_req_0640_2_the_name_of_a_view_follows_what_it_reads() {
    let Some(mut adapter) = open(&store()) else {
        return;
    };
    let one = "gold.one__0a1b";
    let made = || {
        let query = sql!("SELECT id FROM raw.orders");
        let stored = vec![stored("one__0a1b", "gold.one")];
        (vec![view(one, query, "raw.orders")], stored)
    };
    let raw = "raw.orders";
    adapter.write(raw, WriteMode::Append, row(1, "a")).unwrap();
    adapter.name_table("gold.one", one, None).unwrap();
    commit(&mut adapter, made(), &[]).unwrap();
    assert_eq!(ids(&adapter, "gold.one"), Some(vec![1]));

    adapter.write(one, WriteMode::Replace, row(8, "a")).unwrap();
    commit(&mut adapter, made(), &[]).unwrap();
    adapter.write(raw, WriteMode::Append, row(2, "a")).unwrap();
    adapter.commit().unwrap();
    assert_eq!(ids(&adapter, one), Some(vec![1, 2]));
    assert_eq!(ids(&adapter, "gold.one"), Some(vec![1, 2]));
}

#[test]
fn mg_req_0668_a_commit_takes_the_names_that_a_person_gave_up() {
    let Some(mut adapter) = open(&store()) else {
        return;
    };
    let tables = IntermediateTables::on(adapter.session().clone());
    let of_persons = || tables.of_persons().unwrap();
    for statement in [
        sql!("CREATE SCHEMA lake.gold"),
        sql!("CREATE TABLE lake.gold.Sales AS SELECT 99 AS id"),
        sql!("CREATE VIEW lake.gold.stock AS SELECT 98 AS id"),
    ] {
        person(&adapter, &statement);
    }
    let found = of_persons();
    assert!(
        found.contains("gold.Sales") && found.contains("gold.stock"),
        "{found:?}"
    );

    let publish = |adapter: &mut DuckLakeAdapter, takes: &[&str]| {
        for (name, table) in [
            ("gold.sales", "gold.sales__0a1b"),
            ("gold.stock", "gold.stock__0a1b"),
        ] {
            adapter
                .write(table, WriteMode::Replace, row(1, "a"))
                .unwrap();
            adapter.name_table(name, table, None).unwrap();
        }
        commit(adapter, (Vec::new(), Vec::new()), takes)
    };
    // Without what the person accepted for each, they stay.
    assert!(publish(&mut adapter, &["gold.sales"]).is_err());
    adapter.discard().unwrap();
    assert_eq!(ids(&adapter, "gold.Sales"), Some(vec![99]));

    publish(&mut adapter, &["gold.sales", "gold.stock"]).unwrap();
    for name in ["gold.sales", "gold.stock"] {
        assert_eq!(ids(&adapter, name), Some(vec![1]), "{name}");
    }
    let found = of_persons();
    assert!(
        !found.contains("gold.stock") && !found.contains("gold.sales"),
        "{found:?}"
    );
}

/// A name that goes away is one that Mergus gave, in the version of the commit; the view of a person
/// stays.
#[test]
fn mg_req_0544_1_a_commit_takes_names_away() {
    let mut catalog = store();
    catalog.writer = Some(Writer {
        who: "ana".to_owned(),
        run_id: "r1".to_owned(),
    });
    let Some(mut adapter) = open(&catalog) else {
        return;
    };
    let (one, two) = ("intermediate.one", "intermediate.two");
    for name in [one, two] {
        let table = format!("{name}__0a1b");
        adapter
            .write(&table, WriteMode::Replace, row(1, "a"))
            .unwrap();
        adapter.name_table(name, &table, None).unwrap();
    }
    let before = adapter.commit().unwrap();
    person(
        &adapter,
        &sql!("CREATE VIEW lake.intermediate.three AS SELECT 3 AS id"),
    );
    let tables = IntermediateTables::on(adapter.session().clone());
    let given = || tables.given_names().unwrap();
    assert_eq!(given(), BTreeSet::from([one, two].map(str::to_owned)));
    let take = |adapter: &mut DuckLakeAdapter, names: &[&str]| {
        adapter.beside(Beside {
            gone: names.iter().map(|name| (*name).to_owned()).collect(),
            ..Beside::default()
        });
        adapter.commit().unwrap()
    };
    let after = take(
        &mut adapter,
        &[one, "intermediate.three", "intermediate.four"],
    );
    assert_ne!(after, before);
    let last = adapter.session().versions().unwrap().remove(0);
    assert_eq!(last.reason.as_deref(), Some("results"));
    assert_eq!(given(), BTreeSet::from([two.to_owned()]));
    assert_eq!(ids(&adapter, one), None);
    assert_eq!(ids(&adapter, "intermediate.three"), Some(vec![3]));
    // Nothing is left to take away, so no version is made.
    assert_eq!(take(&mut adapter, &[one]), after);
}

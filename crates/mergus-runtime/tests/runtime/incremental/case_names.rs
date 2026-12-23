//! MG-REQ-0408: a database table whose columns include two names equal but for letter case
//! lands in raw with the later one numbered, read by its exact quoted name, and the name is
//! held for later loads.

use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use mergus_ports::{Database, DatabaseLocation};
use mergus_project::{ConfigFile, Source};
use mergus_runtime::{Stores, TableLoad, load_table};
use mergus_security::{PiiKey, SecretString};
use mergus_sim::{DatabaseFaults, SimDatabase};
use mergus_source::{AttachedSource, DatabaseEngine, EngineIdentity, declared_tables};
use serde_json::json;

use crate::incremental::world::{World, texts};
use crate::pii::KEY;

#[cfg(test)]
/// The source `erp` declaring `people`, keyed by `id`.
fn source() -> Source {
    let value = json!({
        "kind": "database",
        "engine": "duckdb",
        "tables": { "people": { "key": "id", "deletes": "none" } },
    });
    Source {
        name: "erp".to_owned(),
        file: ConfigFile {
            path: "sources/erp.toml".to_owned(),
            canonical: value.to_string(),
            value,
        },
    }
}

#[cfg(test)]
/// The source table `people` with the columns `names`, all but `id` `VARCHAR`, answering the
/// read `select` with `values` of `id` and of the second and third columns, under `answered`.
fn attached(
    names: [&str; 3],
    select: &str,
    answered: [&str; 3],
    values: (i64, &str, &str),
) -> (AttachedSource, SimDatabase) {
    let database = SimDatabase::new(1, DatabaseFaults::default());
    let kinds = ["BIGINT", "VARCHAR", "VARCHAR"];
    let text = |values: [&str; 3]| Arc::new(StringArray::from(values.to_vec())) as ArrayRef;
    let described =
        RecordBatch::try_from_iter([("column_name", text(names)), ("column_type", text(kinds))])
            .unwrap();
    database.record_query(
        "SELECT column_name, column_type FROM (DESCRIBE \"erp\".\"people\")",
        Vec::new(),
        vec![described],
    );
    crate::incremental::fixture::record_no_null_keys(&database, "\"erp\".\"people\"", "id");
    let rows = RecordBatch::try_from_iter([
        (
            answered[0],
            Arc::new(Int64Array::from(vec![values.0])) as ArrayRef,
        ),
        (
            answered[1],
            Arc::new(StringArray::from(vec![values.1])) as ArrayRef,
        ),
        (
            answered[2],
            Arc::new(StringArray::from(vec![values.2])) as ArrayRef,
        ),
    ])
    .unwrap();
    database.record_query(select, Vec::new(), vec![rows]);
    let connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    let attached = AttachedSource {
        connection,
        alias: "erp".to_owned(),
        identity: EngineIdentity {
            engine: DatabaseEngine::DuckDb,
            version: "v1.4.2".to_owned(),
        },
    };
    (attached, database)
}

#[cfg(test)]
/// The raw columns of `people`, without the metadata columns.
fn raw_columns(world: &World) -> Vec<String> {
    world
        .raw
        .latest("erp__people")
        .schema()
        .fields()
        .iter()
        .map(|field| field.name().clone())
        .filter(|name| !name.starts_with('_'))
        .collect()
}

#[cfg(test)]
/// The rows of `ops.raw_columns` of the load `load_id`, as `raw_name <- file_name`.
fn recorded(world: &World, load_id: &str) -> Vec<String> {
    let rows = world.ops.latest("raw_columns");
    let ids = texts(&rows, "load_id");
    let raw = texts(&rows, "raw_name");
    let named = texts(&rows, "file_name");
    (0..ids.len())
        .filter(|index| ids[*index].as_deref() == Some(load_id))
        .map(|index| {
            format!(
                "{} <- {}",
                raw[index].clone().unwrap(),
                named[index].clone().unwrap()
            )
        })
        .collect()
}

#[test]
fn mg_req_0408_source_columns_equal_but_for_case_numbered() {
    let source = source();
    let table = declared_tables(&source).remove(0);
    let names = ["id", "City", "city"];
    let select = "SELECT \"id\", \"City\", \"city\" AS \"city_1\" FROM \"erp\".\"people\"";
    let answered = ["id", "City", "city_1"];
    let mut world = World::new();
    let (mut first_source, _) = attached(names, select, answered, (1, "Ana", "ana"));
    let first = world
        .load(&mut first_source, &source, &table, None, None)
        .unwrap();
    assert_eq!(raw_columns(&world), ["id", "City", "city_1"]);
    assert_eq!(
        first
            .renumbered
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["people: city is stored as city_1, because City exists"]
    );
    assert_eq!(
        recorded(&world, &first.load_id),
        ["id <- id", "City <- City", "city_1 <- city"]
    );

    // A second load reads `city` into the same raw column, `city_1`.
    let (mut second_source, _) = attached(names, select, answered, (1, "Eva", "eva"));
    let second = world
        .load(&mut second_source, &source, &table, None, None)
        .unwrap();
    assert!(second.renumbered.is_empty(), "{:?}", second.renumbered);
    assert!(recorded(&world, &second.load_id).is_empty());
    assert_eq!(raw_columns(&world), ["id", "City", "city_1"]);
    let current = world.raw.latest("erp__people");
    assert_eq!(texts(&current, "City"), [Some("Eva".to_owned())]);
    assert_eq!(texts(&current, "city_1"), [Some("eva".to_owned())]);
}

/// MG-REQ-1033: a decision names the column of the source: it holds for the raw column that is
/// numbered, and only for it.
#[test]
fn mg_req_1033_a_numbered_column_keeps_its_decision() {
    let mut source = source();
    source.file.value["pii"] = json!({ "people.city": "pseudonymize" });
    let table = declared_tables(&source).remove(0);
    let select = "SELECT \"id\", \"City\", CAST(\"city\" AS VARCHAR) AS \"city_1\" FROM \
                  \"erp\".\"people\"";
    let answered = ["id", "City", "city_1"];
    let (mut attached, _) = attached(["id", "City", "city"], select, answered, (1, "Ana", "ana"));
    let key = PiiKey::new(SecretString::from(KEY)).unwrap();
    let mut world = World::new();
    let load = TableLoad {
        source: &source,
        table: &table,
        chunk_rows: None,
        raw_version: None,
        ops_version: None,
        pii_key: Some(&key),
    };
    let mut stores = Stores {
        raw: &mut world.raw,
        ops: &mut world.ops,
        clock: &world.clock,
        random: &world.random,
        cancel: None,
        witness: None,
    };
    load_table(&mut stores, &mut attached, &load).unwrap();
    let current = world.raw.latest("erp__people");
    assert_eq!(texts(&current, "City"), [Some("Ana".to_owned())]);
    let pseudonym = key.pseudonym(None, Some("ana"));
    assert!(pseudonym.is_some());
    assert_eq!(texts(&current, "city_1"), [pseudonym]);
}

#[test]
fn mg_req_0408_columns_without_clash_unchanged() {
    let source = source();
    let table = declared_tables(&source).remove(0);
    let names = ["id", "City", "city_1"];
    let select = "SELECT * FROM \"erp\".\"people\"";
    let mut world = World::new();
    let (mut attached, database) = attached(names, select, names, (1, "Ana", "ana"));
    let outcome = world
        .load(&mut attached, &source, &table, None, None)
        .unwrap();
    assert!(outcome.renumbered.is_empty());
    assert_eq!(raw_columns(&world), names);
    assert!(database.queried().iter().any(|(sql, _)| sql == select));
}

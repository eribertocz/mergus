//! What a declaration says besides its columns, by the commands that a person runs: its examples
//! (MG-REQ-0660), a breaking change (MG-REQ-0668) and how far its lineage is trusted (MG-REQ-1129).

use mergus_ports::real::{RealDatabase, RealEnvironment};
use mergus_ports::{Database as _, DatabaseLocation, Environment as _, Extension, SqlValue, sql};
use mergus_runtime::Outcome;
use serde_json::json;

use crate::renaming::shop;

const ORDERS: &str = "code/models/gold/shop/orders.model.yaml";

/// The declaration of the model of the shop with the columns `columns` and the lines `more`.
fn orders(columns: &str, more: &str) -> String {
    format!(
        "pauta: 1\nname: gold.shop.orders\ninputs: {{orders: raw.orders}}\n\
         code: {{duckdb: orders.sql}}\ncolumns: {{{columns}}}\n{more}"
    )
}

#[test]
fn mg_req_0660_1_each_example_says_how_it_ended() {
    let Some(mut machine) = shop("runtime-tries") else {
        return;
    };
    let examples = "examples:\n  - {name: one, given: {orders: [{id: 1}]}, expect: [{id: 1}]}\n  \
                    - {name: two, given: {orders: [{id: 1}]}, expect: [{id: 2}]}\n";
    machine.write(ORDERS, &orders("id: int64", examples));
    let (code, said) = machine.refused("test");
    assert_eq!(code, "MG-0660", "{said}");
    let tried = machine.result("examples").unwrap();
    let path = format!(
        "{}:{}",
        tried[1]["location"]["file"], tried[1]["location"]["line"]
    );
    assert_eq!(path, format!("\"{ORDERS}\":8"));
    let of = |at: usize| json!([tried[at]["model"], tried[at]["name"], tried[at]["met"]]);
    assert_eq!(
        [of(0), of(1)],
        [
            json!(["gold.shop.orders", "one", true]),
            json!(["gold.shop.orders", "two", false])
        ]
    );
    assert!(tried[1]["missing"][0].to_string().contains('2'), "{tried}");
    assert!(tried[1]["extra"][0].to_string().contains('1'), "{tried}");

    machine.write(
        ORDERS,
        &orders("id: int64", &examples.replace("{id: 2}", "{id: 1}")),
    );
    machine.runs("test gold.shop.orders");
    assert_eq!(machine.result("examples").unwrap()[1]["met"], true);
}

#[test]
fn mg_req_0668_3_a_person_accepts_the_change_of_a_table() {
    let Some(mut machine) = shop("runtime-accepts") else {
        return;
    };
    machine.write(ORDERS, &orders("id: int64, twice: int64", ""));
    let sql = "code/models/gold/shop/orders.sql";
    machine.write(sql, "SELECT id, id * 2 AS twice FROM orders\n");
    machine.runs("run");
    machine.write(ORDERS, &orders("id: int64", ""));
    machine.write(sql, "SELECT id FROM orders\n");
    let (code, said) = machine.refused("run");
    assert!(said.contains("twice"), "{code}: {said}");
    let (_, said) = machine.refused("run --accept gold.shop.order");
    assert!(said.contains("gold.shop.order"), "{said}");
    machine.runs("run --accept GOLD.Shop.Orders");
    // The audit log keeps what was accepted.
    // A library is never unloaded, and Windows cannot delete one: it is not in the folder.
    let mut session = RealDatabase::new(&RealEnvironment.cache_dir().unwrap())
        .connect(&DatabaseLocation::InMemory)
        .unwrap();
    session.load_extension(Extension::Sqlite).unwrap();
    let file = machine
        .folder
        .join("shop/mergus/operations/operations.sqlite");
    let file = SqlValue::Text(file.display().to_string());
    let attach = sql!("ATTACH ? AS operations (TYPE sqlite, READ_ONLY)");
    session.execute(&attach, &[file]).unwrap();
    let kept = sql!(
        "SELECT CASE WHEN count(*) <> 1 THEN error('not kept') END \
         FROM operations.main.audit_log \
         WHERE line LIKE '%\"accepted\"%gold.shop.orders%twice%'"
    );
    session.execute(&kept, &[]).unwrap();
}

#[test]
fn mg_req_1129_the_lineage_says_how_far_it_is_trusted() {
    let Some(mut machine) = shop("runtime-trusts") else {
        return;
    };
    let sql = "code/models/gold/shop/orders.sql";
    machine.runs("run");
    let states = |outcome: Option<Outcome>| match outcome {
        Some(Outcome::Document(document)) => {
            let nodes = document.value()["nodes"].as_array().unwrap().clone();
            let of = nodes
                .into_iter()
                .find(|it| it["name"] == document.value()["root"]);
            let of = of.unwrap();
            (of["lineage"].clone(), of["lineage_cause"].clone())
        }
        other => panic!("{other:?}"),
    };
    let lineage = "lineage gold.shop.orders --upstream";
    let (state, cause) = states(machine.does(lineage).outcome);
    assert_eq!((state, cause.is_string()), (json!("complete"), false));
    machine.write(sql, "SELECT id FROM orders\nUNION ALL\nSELECT 9\n");
    machine.runs("run");
    let (state, cause) = states(machine.does(lineage).outcome);
    assert_eq!(state, "partial");
    assert!(cause.as_str().unwrap().contains('3'), "{cause}");

    // Of a model that is not published yet, the project says it.
    machine.write(
        "code/models/gold/shop/made.model.yaml",
        "pauta: 1\nname: gold.shop.made\ncode: {duckdb: made.sql}\ncolumns: {id: int32}\n",
    );
    machine.write("code/models/gold/shop/made.sql", "SELECT 1 AS id\n");
    let (state, cause) = states(machine.does("lineage gold.shop.made --upstream").outcome);
    assert_eq!(state, "none");
    assert!(
        cause.as_str().unwrap().contains("gold.shop.made"),
        "{cause}"
    );
}

//! What a run says of the models it reads: their lineage, and what a failure may say.

use super::{Machine, assert_story};

/// A project of two models of `gold`, a step in between and one that no report sees.
const SHOP: [(&str, &str); 9] = [
    ("code/project.toml", "name = \"shop\"\n"),
    (
        "code/models/base.model.yaml",
        "pauta: 1\nname: gold.base\ncode: {duckdb: base.sql}\ncolumns: {Id: int32}\n",
    ),
    ("code/models/base.sql", "SELECT 1 AS id\n"),
    (
        "code/models/counted.model.yaml",
        "pauta: 1\nname: intermediate.counted\ninputs: {base: gold.base}\n\
         code: {duckdb: counted.sql}\ncolumns: {\"count_star()\": int64, Id: int32}\n",
    ),
    (
        "code/models/counted.sql",
        "SELECT count(*), max(id) AS id FROM base\n",
    ),
    (
        "code/models/total.model.yaml",
        "pauta: 1\nname: gold.total\ninputs: {counted: intermediate.counted}\n\
         code: {duckdb: total.sql}\ncolumns: {Total: int32}\n",
    ),
    ("code/models/total.sql", "SELECT id AS total FROM counted\n"),
    (
        "code/models/apart.model.yaml",
        "pauta: 1\nname: other.apart\ncode: {duckdb: apart.sql}\ncolumns: {id: int32}\n",
    ),
    ("code/models/apart.sql", "SELECT 1 AS id\n"),
];

/// Each run writes the lineage of what it computed, and of what it publishes with the steps before
/// it (MG-REQ-1122.6); a model that no report sees is told (MG-REQ-0389.2).
#[test]
fn mg_req_1122_6_a_run_writes_the_lineage_of_what_it_publishes() {
    let mut machine = Machine::new(&SHOP);
    machine.check();
    machine.run(&["gold.base", "intermediate.counted"]);
    machine.run(&["gold.total"]);
    machine.run(&["gold.total"]);
    assert_story!(machine, "told");
}

/// MG-REQ-1038.2: what DuckDB says of a model that reads or gives personal data is not told.
#[test]
fn mg_req_1038_2_what_duckdb_says_of_personal_data_is_not_told() {
    let mut machine = Machine::new(&SHOP);
    machine.write(
        "code/models/apart.sql",
        "SELECT CAST(error('ana@shop.example') AS INTEGER) AS id\n",
    );
    machine.run(&["other.apart"]);
    assert!(machine.story().contains("ana@shop.example"));
    let personal = SHOP[7]
        .1
        .replace("{id: int32}", "{id: {type: int32, personal_data: true}}");
    machine.write("code/models/apart.model.yaml", &personal);
    machine.story.borrow_mut().clear();
    machine.run(&["other.apart"]);
    let story = machine.story();
    assert!(story.contains("T202"), "{story}");
    assert!(!story.contains("ana@shop.example"), "{story}");
}

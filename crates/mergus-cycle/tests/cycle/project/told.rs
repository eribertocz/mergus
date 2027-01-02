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

/// What a model asks for and Mergus does not run yet stops the run, a model that no report sees is
/// told (MG-REQ-0389.2), and a wrong name says what to do.
#[test]
fn mg_req_0600_what_stops_a_model_is_told() {
    let mut machine = Machine::new(&SHOP);
    let warned = |machine: &Machine| -> Vec<(String, String)> {
        let warnings = machine.view().unwrap().read.warnings;
        let warnings = warnings.iter();
        warnings
            .map(|it| (it.path().to_owned(), it.to_string()))
            .collect()
    };
    let warnings = warned(&machine);
    let [(path, text), (upward, layers)] = warnings.as_slice() else {
        panic!("{warnings:?}");
    };
    // An intermediate that reads gold is told too (MG-REQ-0392).
    assert_eq!(upward, "code/models/counted.model.yaml");
    assert!(layers.contains("`gold.base`"), "{layers}");
    assert_eq!(path, "code/models/apart.model.yaml");
    assert!(text.contains("other.apart"), "{text}");
    machine.write(
        SHOP[7].0,
        "pauta: 1\nname: other.apart\ncode: {duckdb: apart.sql}\n\
         columns: {id: int32, since: timestamptz, until: timestamptz}\n\
         history: {by: id, valid_from: since, valid_to: until}\n",
    );
    machine.run(&["other.apart"]);
    assert!(machine.story().contains("T214"), "{}", machine.story());
    machine.write(
        "code/sources/CRM.toml",
        "kind = \"files\"\nlocation = \"crm\"\n",
    );
    machine.check();
    let hint = "Rename it to the valid name the message suggests.";
    assert!(machine.story().contains(hint), "{}", machine.story());
}

/// A model reads the results of two models, each by its own name (MG-REQ-0388).
#[test]
fn mg_req_0388_a_model_reads_two_results() {
    let mut machine = Machine::new(&SHOP);
    machine.write(
        "code/models/both.model.yaml",
        "pauta: 1\nname: gold.both\ninputs: {base: gold.base, total: intermediate.counted}\n\
         code: {duckdb: both.sql}\ncolumns: {both: int64}\n",
    );
    machine.write(
        "code/models/both.sql",
        "SELECT base.id + \"count_star()\" AS both FROM base, total\n",
    );
    machine.run(&["gold.base", "intermediate.counted", "gold.both"]);
    let story = machine.story();
    assert!(story.contains("finished gold.both true"), "{story}");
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

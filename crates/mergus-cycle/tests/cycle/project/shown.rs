//! The rows of a step (MG-REQ-0680).

use mergus_cycle::{CyclePorts, StepRequest, preview_step};
use mergus_ports::FileSystem as _;

use super::{Machine, assert_story};
use crate::run_cycle::finalizer::Stubborn;

/// A project of two models, one of two steps.
const SHOP: [(&str, &str); 5] = [
    ("code/project.toml", "name = \"shop\"\n"),
    (
        "code/models/orders.model.yaml",
        "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\ncolumns: {id: int32}\n",
    ),
    (
        "code/models/orders.sql",
        "SELECT 1 AS id UNION ALL SELECT 2 UNION ALL SELECT 3 ORDER BY id\n",
    ),
    (
        "code/models/large.model.yaml",
        "pauta: 1\nname: intermediate.large\ninputs: {orders: intermediate.orders}\n\
         code: {duckdb: large.sql}\ncolumns: {total: int64}\n",
    ),
    (
        "code/models/large.sql",
        "WITH big AS (\n  SELECT id FROM orders WHERE id >= 2\n), twice AS (\n  \
         SELECT id, id * 2 AS twice FROM big\n)\nSELECT CAST(sum(twice) AS BIGINT) AS total FROM twice\n",
    ),
];

/// The first rows of `step` of `model`.
fn asked<'a>(model: &'a str, step: Option<&'a str>) -> StepRequest<'a> {
    StepRequest {
        model,
        step,
        offset: 0,
        limit: 10,
        at: None,
    }
}

#[test]
fn mg_req_0680_each_step_is_shown_with_what_it_reads() {
    let mut machine = Machine::new(&SHOP);
    machine.preview(&asked("intermediate.orders", None));
    machine.preview(&asked("intermediate.large", None));
    machine.preview(&asked("intermediate.large", Some("big")));
    machine.preview(&asked("intermediate.large", Some("twice")));
    machine.preview(&StepRequest {
        offset: 1,
        limit: 1,
        at: None,
        ..asked("intermediate.orders", None)
    });
    machine.run(&["intermediate.orders"]);
    machine.preview(&asked("intermediate.large", None));
    assert_story!(machine, "shown");
}

/// The preview of a step keeps the results of the other steps of the model.
#[test]
fn mg_req_0680_3_a_preview_keeps_the_results_of_other_steps() {
    let machine = Machine::new(&SHOP);
    let previews = machine.work().join("previews/intermediate.large");
    let kept = || machine.files.list_dir(&previews).unwrap();
    machine.preview(&asked("intermediate.large", Some("twice")));
    let before = kept();
    assert!(!before.is_empty());
    machine.preview(&asked("intermediate.large", Some("big")));
    assert_eq!(kept(), before);
}

/// MG-REQ-0709: what the cycle of a preview could not clean is a warning of it.
#[test]
fn mg_req_0709_a_preview_says_what_it_leaves() {
    let machine = Machine::new(&SHOP);
    let view = machine.view().unwrap();
    let stubborn = Stubborn {
        inner: &machine.files,
        dir: machine.work().join("runs/preview"),
    };
    let ports = CyclePorts {
        files: &stubborn,
        ..machine.ports()
    };
    let run = ("preview", &machine.cancel);
    let asked = asked("intermediate.orders", None);
    let shown = preview_step(&ports, &view, None, run, &asked).unwrap();
    assert_eq!(shown.page.rows.len(), 3);
    let [warning] = shown.warnings.as_slice() else {
        panic!("{:?}", shown.warnings);
    };
    assert_eq!((warning.code, warning.warning), ("MG-0508", true));
}

#[test]
fn mg_req_0680_a_step_that_cannot_be_shown_says_why() {
    let machine = Machine::new(&SHOP);
    machine.preview(&asked("larg", None));
    machine.preview(&asked("intermediate.large", Some("bigg")));
    machine.write(
        "code/models/orders.sql",
        "SELECT CAST(error('no orders') AS INTEGER) AS id\n",
    );
    machine.preview(&asked("intermediate.orders", None));
    machine.preview(&asked("intermediate.large", Some("big")));
    machine.write(
        "code/models/orders.sql",
        "SELECT nothing FROM (SELECT 1 AS id)\n",
    );
    machine.preview(&asked("intermediate.large", None));
    machine.write("code/models/orders.sql", "SELECT 1 AS id\n");
    machine.cancel.cancel();
    machine.preview(&asked("intermediate.large", None));
    assert_story!(machine, "not_shown");
}

/// A step whose columns only the data say, or whose values cannot leave DuckDB, is computed again
/// in each step that reads it; the last one gives the declared columns.
#[test]
fn mg_req_0680_3_a_step_that_a_run_cannot_carry_is_shown() {
    let machine = Machine::new(&SHOP);
    machine.write(
        "code/models/large.sql",
        "WITH spans AS (\n  SELECT id, to_days(id) AS span FROM orders\n), wide AS (\n  \
         PIVOT orders ON id USING count(*)\n), days AS (\n  \
         SELECT max(datepart('day', span)) AS day FROM spans\n)\n\
         SELECT CAST(day AS INTEGER) + CAST(\"3\" AS INTEGER) AS total FROM days, wide\n",
    );
    for step in [None, Some("spans"), Some("wide"), Some("days")] {
        machine.preview(&asked("intermediate.large", step));
    }
    // Neither its columns are known before its rows, nor can their values leave DuckDB.
    let wide = machine
        .files
        .read(&machine.root().join("code/models/large.sql"));
    let wide = String::from_utf8(wide.unwrap()).unwrap();
    let odd = wide.replace("USING count(*)", "USING max(to_days(id))");
    machine.write("code/models/large.sql", &odd);
    // They are not kept as text for the next one.
    for _ in 0..2 {
        machine.preview(&asked("intermediate.large", Some("wide")));
    }
    // DuckDB prepares no step that nothing reads, until it is shown.
    machine.write(
        "code/models/large.sql",
        "WITH unread AS (\n  SELECT nothing FROM orders\n)\n\
         SELECT CAST(count(*) AS INTEGER) AS total FROM orders\n",
    );
    machine.preview(&asked("intermediate.large", Some("unread")));
    machine.write(
        "code/models/large.sql",
        "PIVOT (SELECT 'total' AS name, id FROM orders) ON name USING CAST(sum(id) AS BIGINT)\n",
    );
    machine.preview(&asked("intermediate.large", None));
    assert_story!(machine, "not_carried");
}

/// A step sees an input by the name that the model writes, whose letters may be of the other case:
/// DuckDB takes for one only those of ASCII (MG-REQ-0608).
#[test]
fn mg_req_0608_a_step_reads_an_input_however_it_is_written() {
    let machine = Machine::new(&SHOP);
    machine.write(
        "code/models/year.model.yaml",
        "pauta: 1\nname: gold.year\ninputs: {\"año\": intermediate.large}\n\
         code: {duckdb: year.sql}\ncolumns: {total: int64}\n",
    );
    machine.write(
        "code/models/year.sql",
        "WITH a AS (\n  SELECT total FROM \"AÑO\"\n)\nSELECT total FROM a\n",
    );
    machine.preview(&asked("gold.year", Some("a")));
    let story = machine.story();
    assert!(story.contains("PreviewedStep"), "{story}");
}

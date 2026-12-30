//! The rows of a step (MG-REQ-0680).

use mergus_cycle::StepRequest;
use mergus_ports::FileSystem as _;

use super::{Machine, assert_story};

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

//! The examples of a model, tried with its own code alone and as the first step of its work
//! (MG-REQ-0660).

use std::collections::BTreeSet;

use mergus_cycle::{Stop, try_examples};
use mergus_ports::CancelToken;

use super::{Machine, assert_story};

/// A model in SQL and one in Python, which read one table, each with an example.
const SHOP: [(&str, &str); 7] = [
    (
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"<directory>/raw\"\n",
    ),
    (
        "code/models/orders.model.yaml",
        "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
         columns: {id: int64, day: date}\n",
    ),
    (
        "code/models/orders.sql",
        "SELECT 1::BIGINT AS id, DATE '2026-01-01' AS day\n",
    ),
    (
        "code/models/days.model.yaml",
        "pauta: 1\nname: intermediate.days\ninputs: {o: intermediate.orders}\n\
         code: {duckdb: days.sql}\ncolumns: {day: date, n: int64}\nexamples:\n  \
         - {name: nothing, given: {o: []}, expect: []}\n  \
         - name: two\n    given: {o: [{id: 1, day: 2026-01-01}, {id: 2, day: 2026-01-01}]}\n    \
         expect: [{day: 2026-01-01, n: 2}]\n",
    ),
    (
        "code/models/days.sql",
        "SELECT day, count(*) AS n FROM o GROUP BY day\n",
    ),
    (
        "code/models/twice.model.yaml",
        "pauta: 1\nname: intermediate.twice\ninputs: {o: intermediate.orders}\n\
         code: {python: {file: twice.py, function: twice}}\ncolumns: {id: int64}\nexamples:\n  \
         - {name: one, given: {o: [{id: 2}]}, expect: [{id: 4}]}\n",
    ),
    (
        "code/models/twice.py",
        "import polars as pl\n\n\ndef twice(o):\n    return o.select(pl.col(\"id\") * 2)\n",
    ),
];

impl Machine {
    /// Tries the examples of `models`.
    fn tries(&self, models: &[&str]) {
        let models: BTreeSet<String> = models.iter().map(|it| (*it).to_owned()).collect();
        let given = self.view().and_then(|view| {
            let run = ("tries", &self.cancel);
            try_examples(&self.ports(), &view, self.python(), run, &models)
        });
        let given = given.map(|found| {
            let found = found.iter().map(|it| format!("{it:#?}\n"));
            found.collect::<String>()
        });
        self.tell(&format!("tries {models:?}"), &given);
    }
}

#[test]
fn mg_req_0660_2_examples_are_tried_first_until_they_pass() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    let days = ["intermediate.orders", "intermediate.days"];
    machine.tries(&days);
    machine.run(&["intermediate.days"]);
    // They are tried again when the code changes, and neither is met now.
    let wrong = "SELECT DATE '2026-01-02' AS day, count(*) AS n FROM o\n";
    machine.write("code/models/days.sql", wrong);
    machine.tries(&days);
    machine.run(&["intermediate.days"]);
    machine.write(
        "code/models/days.sql",
        "SELECT day, CAST(CAST(day AS VARCHAR) AS BIGINT) AS n FROM o\n",
    );
    machine.tries(&days);
    // An example alone changes: its model is not computed again, and the run that selects it says
    // that it is not met, before anything is computed; one that does not select it goes on.
    machine.write("code/models/days.sql", SHOP[4].1);
    let wrong = SHOP[3].1.replace("n: 2", "n: 3");
    machine.write("code/models/days.model.yaml", &wrong);
    machine.run(&["intermediate.days"]);
    // One that is cancelled meanwhile says so.
    machine.interrupted = true;
    machine.run(&["intermediate.days"]);
    machine.interrupted = false;
    machine.cancel = CancelToken::new();
    machine.run(&["intermediate.orders"]);
    machine.write("code/models/days.model.yaml", SHOP[3].1);
    machine.run(&["intermediate.days"]);
    machine.cancel.cancel();
    let models = BTreeSet::from(["intermediate.days".to_owned()]);
    let run = ("cancelled", &machine.cancel);
    let view = machine.view().unwrap();
    let stopped = try_examples(&machine.ports(), &view, None, run, &models);
    assert!(matches!(stopped, Err(Stop::Cancelled)), "{stopped:?}");
    assert_story!(machine, "examples");
}

#[test]
fn mg_req_0660_1_the_examples_of_a_python_model_are_tried() {
    let Some(mut machine) = Machine::new(&SHOP).with_polars() else {
        return;
    };
    if !machine.has_ducklake() {
        return;
    }
    machine.tries(&["intermediate.twice"]);
    machine.run(&["intermediate.twice"]);
    let other = "import polars as pl\n\n\ndef twice(o):\n    return o.select(pl.col(\"id\") * 3)\n";
    machine.write("code/models/twice.py", other);
    machine.run(&["intermediate.twice"]);
    assert_story!(machine, "examples_polars");
}

/// The columns of a `PIVOT` are those of its data, so they are compared with the declared ones when
/// an example is computed (MG-REQ-0630.5).
#[test]
fn mg_req_0660_1_an_example_whose_columns_are_of_its_data() {
    let machine = Machine::new(&SHOP);
    let declaration = "pauta: 1\nname: intermediate.days\ninputs: {o: intermediate.orders}\n\
         code: {duckdb: days.sql}\ncolumns: {day: date, n: int64}\nexamples:\n  \
         - {name: one, given: {o: [{id: 1, day: 2026-01-01}]}, expect: [{day: 2026-01-01, n: 1}]}\n";
    machine.write("code/models/days.model.yaml", declaration);
    for name in ["n", "m"] {
        let sql = format!("PIVOT (SELECT '{name}' AS name, day FROM o) ON name USING count(*)\n");
        machine.write("code/models/days.sql", &sql);
        machine.tries(&["intermediate.days"]);
    }
    assert_story!(machine, "examples_shaped");
}

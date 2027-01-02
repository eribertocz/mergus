//! The commands called with an idempotency key (MG-REQ-1313).

use mergus_ports::FileSystem as _;

use super::{Machine, ask, assert_story, option, word, work};

/// A project of one model.
const PROJECT: [(&str, &str); 3] = [
    (
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"<gold>\"\n",
    ),
    (
        "code/models/orders.model.yaml",
        "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\ncolumns: {id: int32}\n",
    ),
    ("code/models/orders.sql", "SELECT 1 AS id\n"),
];

#[test]
fn mg_req_1313_3_a_cancelled_call_runs_again_with_its_key() {
    let mut machine = Machine::new(&PROJECT);
    if !machine.has_lake() {
        return;
    }
    let key = || option("--idempotency-key", "k1");
    machine.cancelled = true;
    let cancelled = ask!(machine, run, RunRequest, key());
    machine.cancelled = false;
    let ran = ask!(machine, run, RunRequest, key());
    assert_eq!((cancelled.exit_code, ran.exit_code), (7, 0));
    assert!(ran.run_id.is_some());
}

#[test]
fn mg_req_1313_a_key_is_of_its_arguments() {
    let mut machine = Machine::new(&PROJECT);
    for model in ["days", "weeks"] {
        let key = option("--idempotency-key", "k1");
        ask!(machine, new_model, NewModelRequest, word(model), key);
    }
    assert_story!(machine, "key_of_others");
}

#[test]
fn mg_req_1313_a_key_that_cannot_be_kept_says_its_record() {
    let mut machine = Machine::new(&PROJECT);
    let records = work("idempotency");
    machine
        .files
        .create_dir_all(records.parent().unwrap())
        .unwrap();
    machine.files.write(&records, b"not a directory").unwrap();
    let key = option("--idempotency-key", "k1");
    ask!(machine, new_model, NewModelRequest, word("days"), key);
    assert_story!(machine, "key_not_kept");
}

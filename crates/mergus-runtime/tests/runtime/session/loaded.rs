//! The runs of a project that loads a source, and what they write down.

use std::path::Path;

use arrow::array::{Array as _, Int64Array};
use mergus_ops::{Changed, OpsPlace, OpsSettings, read_schedule, update_schedule};
use mergus_ports::{
    Clock as _, Database as _, DatabaseConnection, DatabaseLocation, Extension, FileSystem as _,
    SqlText, SqlValue, sql,
};
use mergus_runtime::{
    CancelToken, CommandError, Listener, Message, Request, ScheduleRequest, Transcript,
};
use serde_json::{Value, json};

use super::running::SHOP;
use super::{Machine, ROOT, Written, ask, assert_story, flag, option, word, work};

/// The project of [`SHOP`] whose orders are the sales of a till, a database; `None` without
/// DuckLake.
fn till() -> Option<Machine> {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return None;
    }
    let directory = machine.directory.display().to_string().replace('\\', "/");
    machine.write(
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"<gold>\"\n",
    );
    machine.write(
        "code/sources/till.toml",
        &format!(
            "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"{directory}/till.duckdb\"\n\
             [tables.sales]\nkey = \"id\"\nincremental = \"sold_at\"\ndeletes = \"none\"\n"
        ),
    );
    machine.write(
        "code/sources/sales.model.yaml",
        "pauta: 1\nname: raw.sales\nexternal: true\ncolumns: {id: int64, sold_at: timestamp}\n",
    );
    machine.write(
        "code/models/orders.model.yaml",
        "pauta: 1\nname: intermediate.orders\ninputs: {raw_sales: raw.sales}\n\
         code: {duckdb: orders.sql}\ncolumns: {id: int64}\n",
    );
    machine.write("code/models/orders.sql", "SELECT id FROM raw_sales\n");
    machine.write(
        "code/models/gold/trade/sales.model.yaml",
        "pauta: 1\nname: gold.trade.sales\ninputs: {orders: intermediate.orders}\n\
         code: {duckdb: sales.sql}\ncolumns: {id: int64}\n",
    );
    sell(
        &machine,
        &[
            "CREATE TABLE sales (id BIGINT, sold_at TIMESTAMP)",
            "INSERT INTO sales VALUES (1, '2026-11-20 10:00:00'), (2, '2026-11-21 10:00:00')",
        ],
    );
    Some(machine)
}

/// Runs `statements` on the till of `machine`.
pub(super) fn sell(machine: &Machine, statements: &[&'static str]) {
    let till = DatabaseLocation::File(machine.directory.join("till.duckdb"));
    let mut session = machine.database.connect(&till).unwrap();
    for &statement in statements {
        session.execute(&SqlText::external(statement), &[]).unwrap();
    }
}

/// Runs `statement`, which fails when it does not find what it looks for, on the operations of
/// `machine`.
pub(super) fn operations_say(machine: &Machine, statement: &'static str) {
    let mut session = operations(
        machine,
        &sql!("ATTACH ? AS operations (TYPE sqlite, READ_ONLY)"),
    );
    session.execute(&SqlText::external(statement), &[]).unwrap();
}

/// Runs `statement`, which changes the operations of `machine`.
pub(super) fn operations_change(machine: &Machine, statement: &'static str) {
    let mut session = operations(machine, &sql!("ATTACH ? AS operations (TYPE sqlite)"));
    session.execute(&SqlText::external(statement), &[]).unwrap();
}

/// A session that `attach` gives the operations of `machine`.
pub(super) fn operations(machine: &Machine, attach: &SqlText) -> Box<dyn DatabaseConnection> {
    let mut session = machine
        .database
        .connect(&DatabaseLocation::InMemory)
        .unwrap();
    let file = machine.ops.file().unwrap().display().to_string();
    session.load_extension(Extension::Sqlite).unwrap();
    session.execute(attach, &[SqlValue::Text(file)]).unwrap();
    session
}

#[test]
fn mg_req_1331_the_loads_of_a_model_say_how_far_they_read() {
    let Some(mut machine) = till() else {
        return;
    };
    // It reads nothing that is loaded.
    machine.write(
        "code/models/gold/trade/alone.model.yaml",
        "pauta: 1\nname: gold.trade.alone\ncode: {duckdb: alone.sql}\ncolumns: {id: int32}\n",
    );
    machine.write("code/models/gold/trade/alone.sql", "SELECT 1 AS id\n");
    ask!(machine, run, RunRequest);
    ask!(machine, why, WhyRequest, word("gold.trade.sales"));
    ask!(machine, why, WhyRequest, word("gold.trade.alone"));
    ask!(machine, status, StatusRequest);
    assert_story!(machine, "watermarks");
}

#[test]
fn mg_req_1121_2_a_table_that_is_not_fresh_is_in_breach() {
    let Some(mut machine) = till() else {
        return;
    };
    machine.write(
        "code/models/gold/trade/mergus.toml",
        "[sales]\nfresh = \"1 hour\"\n",
    );
    ask!(machine, run, RunRequest);
    machine
        .clock
        .sleep(std::time::Duration::from_secs(3 * 3600));
    ask!(machine, status, StatusRequest);
    ask!(machine, why, WhyRequest, word("gold.trade.sales"));
    // A project that cannot be read, here for one declaration, judges no table.
    machine.write("code/models/orders.model.yaml", "pauta: 1\n");
    ask!(machine, status, StatusRequest);
    assert_story!(machine, "breach");
}

/// A run that loads nothing of what `sales` reads ends with a breach of `sales`.
#[test]
fn mg_req_0732_1_a_breach_at_the_end_of_a_run_opens_an_incident() {
    let Some(mut machine) = till() else {
        return;
    };
    machine.write(
        "code/models/gold/trade/mergus.toml",
        "[sales]\nfresh = \"1 hour\"\n",
    );
    machine.write(
        "code/models/gold/trade/apart.model.yaml",
        "pauta: 1\nname: gold.trade.apart\ncode: {duckdb: apart.sql}\ncolumns: {id: int32}\n",
    );
    machine.write("code/models/gold/trade/apart.sql", "SELECT 1 AS id\n");
    ask!(machine, run, RunRequest);
    operations_say(
        &machine,
        "SELECT CASE WHEN count(*) <> 0 THEN error('a breach') END FROM operations.main.alerts \
         WHERE kind = 'freshness_breach'",
    );
    machine
        .clock
        .sleep(std::time::Duration::from_secs(3 * 3600));
    ask!(machine, run, RunRequest, word("gold.trade.apart"));
    operations_say(
        &machine,
        "SELECT CASE WHEN count(*) <> 1 THEN error('no breach') END FROM operations.main.alerts \
         WHERE kind = 'freshness_breach'",
    );
}

#[test]
fn mg_req_1102_2_a_run_writes_down_what_it_loads_and_checks() {
    let Some(mut machine) = till() else {
        return;
    };
    machine.write(
        "code/models/mergus.toml",
        "[orders.warnings]\nrow_count_change = 10\n",
    );
    ask!(machine, run, RunRequest);
    sell(
        &machine,
        &[
            "ALTER TABLE sales ADD COLUMN quantity BIGINT",
            "INSERT INTO sales VALUES (3, '2026-11-22 10:00:00', 4)",
        ],
    );
    ask!(machine, run, RunRequest);
    // What reads the gold tables refuses their schema, and the gate is forced.
    machine.git.refuses = true;
    let totals = "SELECT count(*) AS total FROM sales\n";
    machine.write("code/models/gold/trade/totals.sql", totals);
    machine.write(
        "code/models/gold/trade/totals.model.yaml",
        "pauta: 1\nname: gold.trade.totals\ninputs: {sales: gold.trade.sales}\n\
         code: {duckdb: totals.sql}\ncolumns: {total: int64}\n",
    );
    let accept = || option("--accept", "gold.trade.totals");
    ask!(machine, run, RunRequest, accept());
    let (force, reason) = (flag("--force-schema"), option("--reason", "agreed"));
    ask!(machine, run, RunRequest, accept(), force, reason);
    assert_story!(machine, "written_down");
    for statement in [
        "SELECT CASE WHEN count(*) = 0 THEN error('no loads') END FROM operations.main.loads",
        "SELECT CASE WHEN count(*) = 0 THEN error('no lineage') END FROM operations.main.lineage",
    ] {
        operations_say(&machine, statement);
    }
}

/// Stops the scheduler once it says a decision.
struct Stopping<'a, 'w>(&'a mut Written<'w>, CancelToken);

impl Listener for Stopping<'_, '_> {
    fn hear(&mut self, message: Message<'_>) -> Result<(), CommandError> {
        if matches!(message, Message::Progress(_)) {
            self.1.cancel();
        }
        self.0.hear(message)
    }

    fn transcript(&mut self) -> Transcript {
        self.0.transcript()
    }

    fn replay(&mut self, transcript: &Transcript) -> Result<(), CommandError> {
        self.0.replay(transcript)
    }
}

/// How many incidents of `kind` the operations of `machine` hold.
fn incidents(machine: &Machine, kind: &str) -> i64 {
    let mut session = operations(
        machine,
        &sql!("ATTACH ? AS operations (TYPE sqlite, READ_ONLY)"),
    );
    let count = sql!("SELECT count(*) FROM operations.main.alerts WHERE kind = ?");
    let kind = SqlValue::Text(kind.to_owned());
    let found = session.query_arrow(&count, &[kind]).unwrap();
    let column = found[0].column(0).as_any().downcast_ref::<Int64Array>();
    column.unwrap().value(0)
}

/// Runs the scheduler of `machine`, whose state is `state`, until its first decision, and returns
/// the state it leaves.
fn schedules(machine: &mut Machine, state: &Value) -> Value {
    let place = OpsPlace::in_project(Path::new(ROOT));
    let settings = OpsSettings::new(place, work(""), None);
    let ports = (&machine.ops as _, &machine.files as _, &machine.clock as _);
    let mut change = |_: Option<&str>| Changed {
        state: state.to_string(),
        broken: false,
    };
    update_schedule(ports, &settings, "prod", &mut change).unwrap();
    let words = ["schedule".to_owned()];
    machine.call(&words, |ports, call, listener| {
        let request = <ScheduleRequest as Request>::new([]).unwrap();
        let mut stopping = Stopping(listener, call.cancel.clone());
        mergus_runtime::schedule(ports, call, &request, &mut stopping)
    });
    let left = read_schedule(&machine.ops, &machine.files, &settings, "prod");
    serde_json::from_str(&left.unwrap().unwrap()).unwrap()
}

/// A project whose schedule stops at the first run that fails.
const BRAKED: (&str, &str) = (
    "code/project.toml",
    "name = \"shop\"\n[schedule]\npause_after = 1\n\
     [[triggers]]\nname = \"often\"\ncron = \"* * * * *\"\n",
);

/// MG-REQ-0749.3: a run that no longer holds its lock counts as failed; one that holds it is waited
/// for.
#[test]
fn mg_req_0749_3_a_run_that_is_not_alive_failed() {
    let state = json!({
        "paused": false,
        "failed_runs": 0,
        "run_in_progress": {
            "pid": 7,
            "started_at": "2026-11-22T23:00:00.000Z",
            "run_id": "r1",
            "reasons": ["trigger `often` fired at its time"],
            "selection": [],
            "retries_left": 0,
        },
        "triggers": {},
    });
    for is_alive in [true, false] {
        let mut machine = Machine::new(&[BRAKED]);
        machine.files.create_dir_all(&work("runs")).unwrap();
        let lock = work("runs").join("r1.lock");
        machine.files.write(&lock, b"").unwrap();
        // It ends before its first turn.
        machine.cancelled = true;
        let held = is_alive.then(|| machine.files.lock(&lock).unwrap().unwrap());
        let left = schedules(&mut machine, &state);
        drop(held);
        let failed = i32::from(!is_alive);
        assert_eq!(left["failed_runs"], json!(failed), "{left}");
        assert_eq!(left["run_in_progress"].is_null(), !is_alive, "{left}");
    }
}

/// MG-REQ-0737.2: the brake opens an incident.
#[test]
fn mg_req_0737_2_the_brake_opens_an_incident() {
    let mut machine = Machine::new(&[BRAKED]);
    let state = json!({"paused": false, "failed_runs": 1, "triggers": {}});
    let left = schedules(&mut machine, &state);
    assert_eq!(left["paused"], json!(true), "{left}");
    assert_eq!(incidents(&machine, "emergency_brake"), 1);
}

/// MG-REQ-0732.1: a tick of the scheduler opens the incident of a table that is not fresh.
#[test]
fn mg_req_0732_1_the_scheduler_opens_the_incident_of_a_breach() {
    let Some(mut machine) = till() else {
        return;
    };
    machine.write(
        "code/models/gold/trade/mergus.toml",
        "[sales]\nfresh = \"1 hour\"\n",
    );
    ask!(machine, run, RunRequest);
    machine
        .clock
        .sleep(std::time::Duration::from_secs(3 * 3600));
    assert_eq!(incidents(&machine, "freshness_breach"), 0);
    machine.write(
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"<gold>\"\n\
         [[triggers]]\nname = \"often\"\ncron = \"* * * * *\"\n",
    );
    let state = json!({"paused": false, "failed_runs": 0, "triggers": {}});
    schedules(&mut machine, &state);
    assert_eq!(incidents(&machine, "freshness_breach"), 1);
}

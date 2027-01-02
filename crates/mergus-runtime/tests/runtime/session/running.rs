//! The commands that compute and publish, and what is known of them after.
// size: one harness: a session, and what each command tells while it runs

use std::path::{Path, PathBuf};

use mergus_ports::real::RealFileSystem;
use mergus_ports::{Database as _, DatabaseLocation, FileSystem as _};
use mergus_runtime::{CommandError, Listener, Message, Request as _, RunRequest, Transcript, run};

use super::{Answer, Answering, Machine, ROOT, ask, assert_story, flag, option, word, work};

/// A project whose environment `staging` writes to the gold of `prod`.
pub(super) const SHOP: [(&str, &str); 9] = [
    (
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"<gold>\"\n\
         [environments.staging]\nwarehouse = { location = \"<gold>\" }\n",
    ),
    (
        "code/models/orders.model.yaml",
        "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\ncolumns: {id: int32}\n",
    ),
    (
        "code/models/orders.sql",
        "SELECT 1 AS id UNION ALL SELECT 2 UNION ALL SELECT 3\n",
    ),
    (
        "code/models/gold/trade/sales.model.yaml",
        "pauta: 1\nname: gold.trade.sales\ninputs: {orders: intermediate.orders}\n\
         code: {duckdb: sales.sql}\ncolumns: {id: int32}\n",
    ),
    (
        "code/models/gold/trade/sales.sql",
        "SELECT id FROM orders\n",
    ),
    (
        "code/models/gold/trade/totals.model.yaml",
        "pauta: 1\nname: gold.trade.totals\ninputs: {sales: gold.trade.sales}\n\
         code: {duckdb: totals.sql}\ncolumns: {\"n\": int64}\n",
    ),
    (
        "code/models/gold/trade/totals.sql",
        "SELECT count(*) AS n FROM sales\n",
    ),
    ("code/ossie/latest", "shop.yaml\n"),
    ("code/ossie/shop.yaml", "model: shop\n"),
];

#[test]
fn mg_req_0710_a_run_publishes_and_the_next_one_reuses() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return;
    }
    let first = ask!(machine, run, RunRequest);
    ask!(machine, run, RunRequest, word("intermediate.orders"));
    ask!(machine, status, StatusRequest);
    ask!(
        machine,
        lineage,
        LineageRequest,
        word("gold.trade.sales"),
        flag("--upstream")
    );
    ask!(
        machine,
        lineage,
        LineageRequest,
        word("gold.trade.sales.id"),
        flag("--downstream")
    );
    ask!(machine, why, WhyRequest, word("gold.trade.sales"));
    ask!(
        machine,
        audit,
        AuditRequest,
        word("gold.trade.sales"),
        option("--at", "2026-11-23T00:00:00Z")
    );
    ask!(machine, audit_verify, AuditVerifyRequest);
    let run_id = first.run_id.unwrap();
    ask!(machine, run_status, RunStatusRequest, word(&run_id));
    assert_story!(machine, "run");
}

#[test]
fn mg_req_0710_a_run_that_cannot_publish_says_why() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return;
    }
    ask!(machine, run, RunRequest, word("nothing"));
    ask!(
        machine,
        run,
        RunRequest,
        word("intermediate.orders"),
        option("--max-rows-written", "1")
    );
    ask!(
        machine,
        run,
        RunRequest,
        flag("--force-schema"),
        option("--reason", "agreed")
    );
    ask!(
        machine,
        backfill,
        BackfillRequest,
        word("gold.trade.sales"),
        option("--from", "2026-01-01"),
        option("--to", "2026-01-02")
    );
    for to in ["2026-01-01", "2025-12-31"] {
        ask!(
            machine,
            backfill,
            BackfillRequest,
            word("gold.trade.sales"),
            option("--from", "2026-01-01"),
            option("--to", to)
        );
    }
    for from in ["202-01-01", "2026-1-01", "20260-01-01", "2026-ab-01"] {
        ask!(
            machine,
            backfill,
            BackfillRequest,
            word("gold.trade.sales"),
            option("--from", from)
        );
    }
    assert_story!(machine, "run_refused");
}

#[test]
fn mg_req_0710_a_run_that_fails_says_why() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return;
    }
    machine.write(
        "code/models/orders.sql",
        "SELECT CAST(error('no orders') AS INTEGER) AS id\n",
    );
    let failed = ask!(machine, run, RunRequest, word("intermediate.orders"));
    ask!(machine, why, WhyRequest, word("intermediate.orders"));
    let run_id = failed.run_id.unwrap();
    ask!(
        machine,
        run_status,
        RunStatusRequest,
        word(&run_id),
        flag("--wait")
    );
    // The source has no such table: nothing says what is wrong with the project.
    machine.write(
        "code/sources/till.toml",
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"<gold>/till.duckdb\"\n\
         [tables.sales]\nkey = \"id\"\n",
    );
    machine.write(
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"<gold>/raw\"\n",
    );
    machine.write(
        "code/sources/sales.model.yaml",
        "pauta: 1\nname: raw.sales\nexternal: true\ncolumns: {id: int64}\n",
    );
    machine.write(
        "code/models/arrivals.model.yaml",
        "pauta: 1\nname: intermediate.arrivals\ninputs: {raw_sales: raw.sales}\n\
         code: {duckdb: arrivals.sql}\ncolumns: {id: int64}\n",
    );
    machine.write("code/models/arrivals.sql", "SELECT id FROM raw_sales\n");
    let store = machine.directory.join("gold/raw");
    RealFileSystem.create_dir_all(&store).unwrap();
    let till = DatabaseLocation::File(machine.directory.join("gold/till.duckdb"));
    drop(machine.database.connect(&till).unwrap());
    ask!(machine, run, RunRequest, word("intermediate.arrivals"));
    machine.cancelled = true;
    ask!(machine, run, RunRequest, word("intermediate.orders"));
    assert_story!(machine, "run_failed");
}

#[test]
fn mg_req_1222_an_environment_is_compared_and_promoted() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return;
    }
    ask!(machine, run, RunRequest);
    machine.write(
        "code/models/gold/trade/totals.model.yaml",
        "pauta: 1\nname: gold.trade.totals\ninputs: {sales: gold.trade.sales}\n\
         code: {duckdb: totals.sql}\ncolumns: {\"n\": int64, one: int32}\n",
    );
    machine.write(
        "code/models/gold/trade/totals.sql",
        "SELECT count(*) AS n, 1 AS one FROM sales\n",
    );
    ask!(machine, run, RunRequest, option("--env", "staging"));
    ask!(machine, diff, DiffRequest, word("prod"), word("staging"));
    let to = || option("--to", "prod");
    ask!(
        machine,
        promote,
        PromoteRequest,
        word("staging"),
        option("--to", "dev")
    );
    ask!(
        machine,
        promote,
        PromoteRequest,
        word("staging"),
        to(),
        flag("--dry-run")
    );
    ask!(machine, promote, PromoteRequest, word("staging"), to());
    machine.person = Answering(Answer::Text("no".to_owned()));
    ask!(machine, promote, PromoteRequest, word("staging"), to());
    for merged in [false, true] {
        machine.git.merged = merged;
        ask!(
            machine,
            promote,
            PromoteRequest,
            word("staging"),
            to(),
            flag("--yes")
        );
    }
    assert_story!(machine, "promote");
}

#[test]
fn mg_req_1226_an_environment_goes_back_once_confirmed() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return;
    }
    ask!(machine, run, RunRequest);
    machine.write("code/models/orders.sql", "SELECT 4 AS id\n");
    ask!(machine, run, RunRequest);
    ask!(
        machine,
        rollback,
        RollbackRequest,
        word("prod"),
        flag("--dry-run")
    );
    ask!(machine, rollback, RollbackRequest, word("prod"));
    // A key keeps no refusal: the same words ask again.
    let key = || option("--idempotency-key", "k1");
    ask!(machine, rollback, RollbackRequest, word("prod"), key());
    machine.person = Answering(Answer::Text("prod".to_owned()));
    ask!(machine, rollback, RollbackRequest, word("prod"), key());
    ask!(
        machine,
        rollback,
        RollbackRequest,
        word("prod"),
        flag("--yes")
    );
    assert_story!(machine, "rollback");
}

#[test]
fn mg_req_0750_a_schedule_is_shown_paused_and_resumed() {
    let mut machine = Machine::new(&SHOP);
    machine.write(
        "code/project.toml",
        "name = \"shop\"\n[environments.dev-ana]\n\
         [[triggers]]\nname = \"nightly\"\ncron = \"0 3 * * 1-5\"\n\
         [[triggers]]\nname = \"sales\"\nsource = \"till\"\nevery = \"5 minutes\"\n",
    );
    machine.write(
        "code/sources/till.toml",
        "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"till\" }\n\
         [tables.sales]\nincremental = \"at\"\n",
    );
    ask!(machine, schedule_status, ScheduleStatusRequest);
    ask!(machine, schedule_pause, SchedulePauseRequest);
    ask!(machine, schedule_status, ScheduleStatusRequest);
    let key = || option("--idempotency-key", "k1");
    ask!(machine, schedule_resume, ScheduleResumeRequest, key());
    ask!(machine, schedule_resume, ScheduleResumeRequest, key());
    ask!(machine, schedule_pause, SchedulePauseRequest, key());
    ask!(
        machine,
        schedule_pause,
        SchedulePauseRequest,
        option("--env", "dev-ana")
    );
    machine.cancelled = true;
    ask!(machine, schedule, ScheduleRequest);
    assert_story!(machine, "schedule");
}

#[test]
fn mg_req_1222_a_promotion_of_an_old_plan_runs_again() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return;
    }
    ask!(machine, run, RunRequest);
    // Each reads the one before, so that they run in order.
    for (name, input, text) in [
        ("totals", "sales", "SELECT 1 + count(*) AS n FROM sales\n"),
        ("best", "totals", "SELECT max(n) AS n FROM totals\n"),
        ("worst", "best", "SELECT min(n) AS n FROM best\n"),
    ] {
        let path = format!("code/models/gold/trade/{name}");
        let declared = format!(
            "pauta: 1\nname: gold.trade.{name}\ninputs: {{{input}: gold.trade.{input}}}\n\
             code: {{duckdb: {name}.sql}}\ncolumns: {{\"n\": int64}}\n"
        );
        machine.write(&format!("{path}.model.yaml"), &declared);
        machine.write(&format!("{path}.sql"), text);
    }
    ask!(machine, run, RunRequest, option("--env", "staging"));
    // `prod` moves after `staging` was planned.
    machine.write("code/models/orders.sql", "SELECT 4 AS id\n");
    ask!(machine, run, RunRequest, word("+gold.trade.sales"));
    // The question says how many models run again.
    machine.person = Answering(Answer::Text("no".to_owned()));
    let to = option("--to", "prod");
    ask!(machine, promote, PromoteRequest, word("staging"), to);
    let arguments = || [word("staging"), option("--to", "prod"), flag("--yes")];
    let [source, to, yes] = arguments();
    ask!(machine, promote, PromoteRequest, source, to, yes);
    let [source, to, yes] = arguments();
    ask!(machine, promote, PromoteRequest, source, to, yes);
    assert_story!(machine, "promote_again");
}

/// Hears whether the lease of `prod` is held when the diagnostics of its run come.
struct Watching<'f> {
    files: &'f dyn mergus_ports::FileSystem,
    lease: PathBuf,
    held: Option<bool>,
}

impl Listener for Watching<'_> {
    fn hear(&mut self, message: Message<'_>) -> Result<(), CommandError> {
        if let Message::Diagnostic(_) = message {
            self.held = Some(self.files.exists(&self.lease).unwrap());
        }
        Ok(())
    }

    fn transcript(&mut self) -> Transcript {
        Transcript::default()
    }

    fn replay(&mut self, _: &Transcript) -> Result<(), CommandError> {
        Ok(())
    }
}

/// The finalizer removes the lease: it is there when the run tells its diagnostics, here that
/// of the key that blocks it.
#[test]
fn mg_req_1102_6_a_run_holds_its_lease_until_it_is_reported() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return;
    }
    machine.write(
        "code/models/orders.model.yaml",
        "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
         columns: {id: int32}\nkey: [id]\n",
    );
    machine.write(
        "code/models/orders.sql",
        "SELECT 1 AS id UNION ALL SELECT 1\n",
    );
    let lease = Path::new(ROOT).join("mergus/published/catalog/envs/prod/.lease");
    let mut held = None;
    machine.call(&[], |ports, call, _| {
        let mut watching = Watching {
            files: ports.files,
            lease: lease.clone(),
            held: None,
        };
        let request = RunRequest::new([]).unwrap();
        let done = run(ports, call, &request, &mut watching);
        held = watching.held;
        done
    });
    assert_eq!(held, Some(true));
    assert!(!machine.files.exists(&lease).unwrap());
}

/// The run lock comes before the lease and the move: without it nothing moves.
#[test]
fn mg_req_0734_1_a_rollback_takes_its_run_lock_first() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return;
    }
    ask!(machine, run, RunRequest);
    machine.write("code/models/orders.sql", "SELECT 4 AS id\n");
    ask!(machine, run, RunRequest);
    let locks = work("runs");
    machine.files.remove_dir_all(&locks).unwrap();
    machine.files.write(&locks, b"not a directory").unwrap();
    let yes = flag("--yes");
    let refused = ask!(machine, rollback, RollbackRequest, word("prod"), yes);
    assert_ne!(refused.exit_code, 0);
    let to_lock = locks.display().to_string();
    let says = &refused.diagnostics[0].message;
    assert!(says.to_string().contains(&to_lock), "{says}");
}

//! The commands that compute and publish, and what is known of them after.

use mergus_ports::real::RealFileSystem;
use mergus_ports::{Database as _, DatabaseLocation, FileSystem as _, SqlText};

use super::{Answer, Answering, Machine, ask, assert_story, flag, option, word};

/// A project whose environment `staging` writes to the gold of `prod`.
const SHOP: [(&str, &str); 6] = [
    (
        "project.toml",
        "name = \"shop\"\n[gold]\nprofile = \"local\"\nlocation = \"<gold>\"\n\
         [environments.staging]\ngold = { profile = \"local\", location = \"<gold>\" }\n",
    ),
    (
        "models/orders.sql",
        "SELECT 1 AS id UNION ALL SELECT 2 UNION ALL SELECT 3\n",
    ),
    ("models/gold/trade/sales.sql", "SELECT id FROM orders\n"),
    (
        "models/gold/trade/totals.sql",
        "SELECT count(*) AS n FROM sales\n",
    ),
    ("ossie/latest", "shop.yaml\n"),
    ("ossie/shop.yaml", "model: shop\n"),
];

#[test]
fn mg_req_0710_a_run_publishes_and_the_next_one_reuses() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return;
    }
    let first = ask!(machine, run, RunRequest);
    ask!(machine, run, RunRequest, word("orders"));
    ask!(machine, status, StatusRequest);
    ask!(
        machine,
        lineage,
        LineageRequest,
        word("sales"),
        flag("--upstream")
    );
    ask!(
        machine,
        lineage,
        LineageRequest,
        word("sales.id"),
        flag("--downstream")
    );
    ask!(machine, why, WhyRequest, word("sales"));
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
        word("orders"),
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
        word("sales"),
        option("--from", "2026-01-01"),
        option("--to", "2026-01-02")
    );
    for to in ["2026-01-01", "2025-12-31"] {
        ask!(
            machine,
            backfill,
            BackfillRequest,
            word("sales"),
            option("--from", "2026-01-01"),
            option("--to", to)
        );
    }
    for from in ["202-01-01", "2026-1-01", "20260-01-01", "2026-ab-01"] {
        ask!(
            machine,
            backfill,
            BackfillRequest,
            word("sales"),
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
    machine.write("models/orders.sql", "SELECT error('no orders') AS id\n");
    let failed = ask!(machine, run, RunRequest, word("orders"));
    ask!(machine, why, WhyRequest, word("orders"));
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
        "sources/till.toml",
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"<gold>/till.duckdb\"\n\
         [tables.sales]\nkey = \"id\"\n",
    );
    machine.write(
        "project.toml",
        "name = \"shop\"\n[raw]\nprofile = \"local\"\nlocation = \"<gold>/raw\"\n\
         [ops]\nprofile = \"local\"\nlocation = \"<gold>/ops\"\n",
    );
    machine.write("models/arrivals.sql", "SELECT id FROM raw.till__sales\n");
    for zone in ["gold/raw", "gold/ops"] {
        let directory = machine.directory.join(zone);
        RealFileSystem.create_dir_all(&directory).unwrap();
    }
    let till = DatabaseLocation::File(machine.directory.join("gold/till.duckdb"));
    drop(machine.database.connect(&till).unwrap());
    ask!(machine, run, RunRequest, word("arrivals"));
    machine.cancelled = true;
    ask!(machine, run, RunRequest, word("orders"));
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
        "models/gold/trade/totals.sql",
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
    machine.write("models/orders.sql", "SELECT 4 AS id\n");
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
        "project.toml",
        "name = \"shop\"\n[environments.dev-ana.gold]\nprofile = \"local\"\nlocation = \"dev\"\n\
         [[triggers]]\nname = \"nightly\"\ncron = \"0 3 * * 1-5\"\n\
         [[triggers]]\nname = \"sales\"\nsource = \"till\"\nevery = \"5m\"\n",
    );
    machine.write(
        "sources/till.toml",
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
    machine.write(
        "models/gold/trade/totals.sql",
        "SELECT count(*) AS n, 1 AS one FROM sales\n",
    );
    ask!(machine, run, RunRequest, option("--env", "staging"));
    // `prod` moves after `staging` was planned.
    machine.write("models/orders.sql", "SELECT 4 AS id\n");
    ask!(machine, run, RunRequest, word("+sales"));
    let arguments = || [word("staging"), option("--to", "prod"), flag("--yes")];
    let [source, to, yes] = arguments();
    ask!(machine, promote, PromoteRequest, source, to, yes);
    let [source, to, yes] = arguments();
    ask!(machine, promote, PromoteRequest, source, to, yes);
    assert_story!(machine, "promote_again");
}

#[test]
fn mg_req_1331_the_loads_of_a_model_say_how_far_they_read() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return;
    }
    let directory = machine.directory.display().to_string().replace('\\', "/");
    machine.write(
        "project.toml",
        &format!(
            "name = \"shop\"\n[gold]\nprofile = \"local\"\nlocation = \"<gold>\"\n\
             [raw]\nprofile = \"local\"\nlocation = \"{directory}/raw\"\n\
             [ops]\nprofile = \"local\"\nlocation = \"{directory}/ops\"\n"
        ),
    );
    machine.write(
        "sources/till.toml",
        &format!(
            "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"{directory}/till.duckdb\"\n\
             [tables.sales]\nkey = \"id\"\nincremental = \"sold_at\"\ndeletes = \"none\"\n"
        ),
    );
    machine.write("models/orders.sql", "SELECT id FROM raw.till__sales\n");
    for zone in ["raw", "ops"] {
        RealFileSystem
            .create_dir_all(&machine.directory.join(zone))
            .unwrap();
    }
    let till = DatabaseLocation::File(machine.directory.join("till.duckdb"));
    let mut session = machine.database.connect(&till).unwrap();
    for statement in [
        "CREATE TABLE sales (id BIGINT, sold_at TIMESTAMP)",
        "INSERT INTO sales VALUES (1, '2026-11-20 10:00:00'), (2, '2026-11-21 10:00:00')",
    ] {
        session.execute(&SqlText::external(statement), &[]).unwrap();
    }
    drop(session);
    ask!(machine, run, RunRequest);
    // The catalog of the loads is a real file: the files of the project say it is there.
    for zone in ["raw", "ops"] {
        let catalog = machine.directory.join(zone).join("catalog.ducklake");
        machine
            .files
            .create_dir_all(catalog.parent().unwrap())
            .unwrap();
        machine.files.write(&catalog, b"").unwrap();
    }
    ask!(machine, why, WhyRequest, word("sales"));
    ask!(machine, status, StatusRequest);
    assert_story!(machine, "watermarks");
}

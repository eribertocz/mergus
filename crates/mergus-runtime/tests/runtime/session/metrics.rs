//! The metrics of a project: the Menura that checks them (MG-REQ-0221), a project that has none or
//! lost them (MG-REQ-0751), and a gold that moved after it was published (MG-REQ-0530).

use std::path::Path;

use mergus_ports::real::RealFileSystem;
use mergus_ports::{Disk, FileSystem as _};
use mergus_runtime::Done;
use mergus_sim::SimEnvironment;

use super::running::SHOP;
use super::{Machine, ROOT, ask, flag, option, word};

/// The code of each diagnostic of `done`.
fn codes(done: &Done) -> Vec<&str> {
    let diagnostics = done.diagnostics.iter();
    diagnostics.map(|it| it.code).collect()
}

impl Machine {
    /// Forgets the story so far.
    fn anew(&self) {
        self.story.borrow_mut().clear();
    }

    /// Checks that the story since [`Self::anew`] says `text`, or that it does not.
    fn says(&self, text: &str, said: bool) {
        let story = self.story();
        assert_eq!(story.contains(text), said, "{text}: {story}");
    }
}

/// What a run without a semantic model says (MG-REQ-0751.5).
const NONE: &str = "This project has no metrics";

#[test]
fn mg_req_0751_4_a_run_never_loses_its_metrics_unsaid() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return;
    }
    assert_eq!(ask!(machine, run, RunRequest).exit_code, 0);
    machine.says(NONE, false);
    let ossie = Path::new(ROOT).join("code/ossie");
    machine.files.remove_dir_all(&ossie).unwrap();
    let lost = ask!(machine, run, RunRequest);
    assert_eq!((lost.exit_code, codes(&lost)), (1, vec!["MG-0721"]));
    let yes = flag("--yes");
    let to = option("--to", "prod");
    let lost = ask!(machine, promote, PromoteRequest, word("staging"), to, yes);
    assert_eq!((lost.exit_code, codes(&lost)), (1, vec!["MG-0721"]));

    machine.anew();
    let (force, reason) = (flag("--force-schema"), option("--reason", "agreed"));
    let forced = ask!(machine, run, RunRequest, force, reason);
    assert_eq!(forced.exit_code, 0);
    for said in ["MG-0721", "MG-0214", "agreed", NONE] {
        machine.says(said, true);
    }
    // Nothing is left to lose, and each command says there are no metrics.
    machine.anew();
    assert_eq!(ask!(machine, run, RunRequest).exit_code, 0);
    machine.says("MG-0721", false);
    machine.says(NONE, true);
    machine.anew();
    ask!(machine, status, StatusRequest);
    machine.says(NONE, true);
    machine.anew();
    ask!(machine, plan, PlanRequest);
    machine.says(NONE, true);
}

#[test]
fn mg_req_0221_6_doctor_says_which_menura() {
    let mut machine = Machine::new(&SHOP);
    ask!(machine, doctor, DoctorRequest);
    let version = mergus_contracts::names::MENURA_VERSION;
    machine.says(&[version, " ("].concat(), true);
    machine.says("the environment variable `MERGUS_MENURA`", true);

    let paths = |vars: &[(&str, &str)]| {
        SimEnvironment::new(vars.iter().copied(), None)
            .with_current_dir(ROOT)
            .with_cache_dir("/home/ana/.cache")
    };
    machine.anew();
    machine.environment = paths(&[("PATH", "/usr/bin")]);
    assert_eq!(codes(&ask!(machine, doctor, DoctorRequest)), [""; 0]);
    machine.says("the next run downloads it", true);

    machine.anew();
    machine.environment = paths(&[("MERGUS_MENURA", "bin/menura")]);
    let done = ask!(machine, doctor, DoctorRequest);
    assert_eq!(codes(&done), ["MG-0206"]);

    // A project without metrics needs none.
    let ossie = Path::new(ROOT).join("code/ossie");
    machine.files.remove_dir_all(&ossie).unwrap();
    machine.anew();
    assert_eq!(codes(&ask!(machine, doctor, DoctorRequest)), [""; 0]);
    machine.says("menura", false);
}

#[test]
fn mg_req_0221_a_run_without_menura_writes_nothing() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return;
    }
    machine.environment =
        SimEnvironment::new([("MERGUS_NO_DOWNLOAD", "1")], None).with_current_dir(ROOT);
    let done = ask!(machine, run, RunRequest);
    assert_eq!((done.exit_code, codes(&done)), (1, vec!["MG-0215"]));
    let gold = machine.directory.join("gold");
    assert_eq!(RealFileSystem.list_dir(&gold).unwrap().len(), 0);
}

#[test]
fn mg_req_0530_5_a_rollback_past_a_move_is_refused() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return;
    }
    machine.write(
        "code/models/gold/trade/totals.model.yaml",
        "pauta: 1\nname: gold.trade.totals\ninputs: {sales: gold.trade.sales}\n\
         code: {duckdb: totals.sql}\ncolumns: {\"n\": int64, one: int32}\n",
    );
    for totals in [
        "SELECT count(*) AS n, 1 AS one FROM sales\n",
        "SELECT count(*) AS n, 2 AS one FROM sales\n",
    ] {
        machine.write("code/models/gold/trade/totals.sql", totals);
        assert_eq!(ask!(machine, run, RunRequest).exit_code, 0);
    }
    let (old, new) = (machine.gold(), [machine.gold().as_str(), "-new"].concat());
    machine.copy(Path::new(&old), Path::new(&new));
    let (from, to) = (Path::new(&old), Path::new(&new));
    for name in ["catalog.sqlite", "catalog.sqlite-wal"] {
        if RealFileSystem.exists(&from.join(name)).unwrap() {
            RealFileSystem.create_dir_all(to).unwrap();
            let bytes = RealFileSystem.read(&from.join(name)).unwrap();
            RealFileSystem.write(&to.join(name), &bytes).unwrap();
        }
    }
    machine.write("code/project.toml", &SHOP[0].1.replace("<gold>", &new));
    let (dry, yes) = (flag("--dry-run"), flag("--yes"));
    for how in [dry, yes] {
        let done = ask!(machine, rollback, RollbackRequest, word("prod"), how);
        assert_eq!((done.exit_code, codes(&done)), (1, vec!["MG-1214"]));
    }
    machine.write("code/project.toml", SHOP[0].1);
    let yes = flag("--yes");
    let done = ask!(machine, rollback, RollbackRequest, word("prod"), yes);
    assert_eq!((done.exit_code, codes(&done)), (0, Vec::new()));
}

/// MG-REQ-0751.5: a project that publishes nothing lacks no metrics.
#[test]
fn mg_req_0751_5_a_plan_that_publishes_nothing_says_nothing_of_metrics() {
    let mut machine = Machine::new(&[
        ("code/project.toml", "name = \"shop\"\n"),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders.sql", "SELECT 1 AS id\n"),
    ]);
    assert_eq!(ask!(machine, plan, PlanRequest).exit_code, 0);
    machine.says(NONE, false);
    machine.write(
        "code/models/gold/trade/sales.model.yaml",
        "pauta: 1\nname: gold.trade.sales\ncode: {duckdb: sales.sql}\ncolumns: {id: int32}\n",
    );
    machine.write("code/models/gold/trade/sales.sql", "SELECT 1 AS id\n");
    assert_eq!(ask!(machine, plan, PlanRequest).exit_code, 0);
    machine.says(NONE, true);
}

/// MG-REQ-0538.4: what writes in an environment is refused by the places of that one alone, and a
/// warning of them refuses nothing.
#[test]
fn mg_req_0538_4_the_places_of_the_environment_written_are_checked() {
    let mut machine = Machine::new(&[
        (
            "code/project.toml",
            "name = \"shop\"\n[files]\nlocation = \"/share/files\"\n\
             [environments.qa]\nwarehouse = { location = \"code/store\" }\n\
             [environments.staging]\n",
        ),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders.sql", "SELECT 1 AS id\n"),
    ]);
    let network = Some("nfs4".to_owned());
    let disk = Disk {
        network,
        encrypted: None,
        ..Disk::default()
    };
    machine.files.set_disk(Path::new("/share"), disk);
    let mut promoted = |from: &str, to: &str| {
        let to = option("--to", to);
        let yes = flag("--yes");
        let done = ask!(machine, promote, PromoteRequest, word(from), to, yes);
        codes(&done).contains(&"MG-0514")
    };
    assert!(promoted("staging", "qa"));
    assert!(!promoted("qa", "staging"));
}

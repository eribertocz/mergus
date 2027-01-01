//! The versions of the store: named by a number, a date or a time (MG-REQ-0552), and read by a
//! preview (MG-REQ-0680.5).

use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch, RecordBatchIterator};
use mergus_adapter::{StorageAdapter as _, WriteMode};
use mergus_adapter_ducklake::{Beside, DuckLakeAdapter, StoredRow, store_catalog};
use mergus_contracts::time::rfc3339;
use mergus_cycle::{CyclePorts, StepRequest, Stop, Version, preview_step, version_at, versions};
use mergus_ports::real::RealClock;
use mergus_ports::{
    Clock as _, Database as _, DatabaseLocation, DuckLakeAccess, FileSystem as _, SqlText,
    Timestamp, Writer,
};
use mergus_project::{VersionName, read_configuration};
use mergus_sim::{ClockFaults, SimClock};

use super::Machine;
use super::computed::{SHOP, sold};

/// The table of `intermediate.orders` of one definition.
const STORED: &str = "orders__0a1b2c3d";

/// The name of the view and of the table of a gold model.
const GOLD: [&str; 2] = ["gold.shop.totals", "gold.shop.totals__0a1b2c3d"];

impl Machine {
    /// Its store, whose versions `ana` writes in the run `r1`.
    fn store(&self) -> DuckLakeAdapter {
        let configuration = read_configuration(&self.files, &self.root()).unwrap();
        let mut catalog = store_catalog(&configuration.warehouse(&self.root()), None).unwrap();
        catalog.writer = Some(Writer {
            who: "ana".to_owned(),
            run_id: "r1".to_owned(),
        });
        DuckLakeAdapter::open(&self.database, &catalog, Arc::new(RealClock::new())).unwrap()
    }

    /// Stores `rows`, each an id and an amount, as the result of `intermediate.orders` that
    /// `environment` computed; returns the number of the version.
    fn keep(&self, environment: &str, physical: &str, rows: &[(i64, i64)]) -> i64 {
        let mut store = self.store();
        let columns = [
            rows.iter().map(|row| row.0).collect::<Vec<_>>(),
            rows.iter().map(|row| row.1).collect(),
        ];
        let [ids, amounts] = columns.map(|it| Arc::new(Int64Array::from(it)) as ArrayRef);
        let batch = RecordBatch::try_from_iter([("id", ids), ("amount", amounts)]).unwrap();
        let schema = batch.schema();
        let row = StoredRow {
            shape: String::new(),
            physical: physical.to_owned(),
            model: "intermediate.orders".to_owned(),
            fingerprint: "f1".to_owned(),
            environment: environment.to_owned(),
            written_at: RealClock::new().now(),
        };
        let batches = Box::new(RecordBatchIterator::new([Ok(batch)], schema));
        store
            .write(&row.table(), WriteMode::Replace, batches)
            .unwrap();
        store.beside(Beside {
            stored: vec![row],
            replaces_others: true,
            views: Vec::new(),
            takes: std::collections::BTreeSet::new(),
            publication: None,
        });
        store.commit().unwrap().as_str().parse().unwrap()
    }

    /// The ports of a command that starts now.
    fn now<'a>(&'a self, clock: &'a RealClock) -> CyclePorts<'a> {
        CyclePorts {
            clock,
            ..self.ports()
        }
    }

    /// The versions that changed `table`, at most `limit`.
    fn versions(&self, table: Option<&str>, limit: usize) -> Vec<Version> {
        let read = self.view().unwrap().read;
        versions(&self.ports(), &read, table, limit).unwrap()
    }

    /// The number of the version `name` names, or the code, the message and the hint of why none.
    fn named(&self, name: &VersionName) -> Result<i64, [String; 3]> {
        let (read, clock) = (self.view().unwrap().read, RealClock::new());
        match version_at(&self.now(&clock), &read, ("it", name)) {
            Ok(version) => Ok(version.number),
            Err(Stop::Refused(found)) => {
                assert_eq!(found.len(), 1, "{found:?}");
                let found = &found[0];
                let hint = found.hint.as_ref().unwrap().to_string();
                Err([found.code.to_string(), found.message.to_string(), hint])
            }
            Err(stop) => panic!("{stop:?}"),
        }
    }

    /// The rows of the last step of `model` at the version `at`, or the message of its one error.
    fn rows_at(&self, model: &str, at: Option<i64>) -> Result<Vec<Vec<String>>, String> {
        let asked = StepRequest {
            model,
            step: None,
            offset: 0,
            limit: 10,
            at,
        };
        let run = ("preview", &self.cancel);
        let view = self.view().unwrap();
        match preview_step(&self.ports(), &view, None, run, &asked) {
            Ok(shown) => {
                let rows = shown.page.rows.into_iter();
                Ok(rows
                    .map(|row| row.into_iter().map(Option::unwrap_or_default).collect())
                    .collect())
            }
            Err(Stop::Refused(found)) if found.len() == 1 => Err(found[0].message.to_string()),
            Err(stop) => panic!("{stop:?}"),
        }
    }

    /// Runs `statement` on its store, attached as `lake`, as another program does.
    fn elsewhere(&self, statement: &'static str) {
        let configuration = read_configuration(&self.files, &self.root()).unwrap();
        let mut catalog = store_catalog(&configuration.warehouse(&self.root()), None).unwrap();
        catalog.alias = "lake".to_owned();
        let mut session = self.database.connect(&DatabaseLocation::InMemory).unwrap();
        session
            .attach_ducklake(&catalog, &DuckLakeAccess::default())
            .unwrap();
        session.execute(&SqlText::external(statement), &[]).unwrap();
    }
}

/// A project whose source has two sales, loaded.
fn loaded() -> Option<Machine> {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return None;
    }
    sold(
        &machine,
        &[
            "CREATE TABLE sales (id BIGINT, amount BIGINT)",
            "INSERT INTO sales VALUES (1, 10), (2, 20)",
        ],
    );
    machine.run(&["+intermediate.cities"]);
    Some(machine)
}

// size: one store over the versions that every form of a name is tried on
#[test]
fn mg_req_0552_versions_named_by_number_or_date() {
    let machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    assert_eq!(machine.versions(None, 20), []);
    let [code, message, hint] = machine.named(&VersionName::Number(1)).unwrap_err();
    assert_eq!(code, "MG-0518");
    assert!(
        message.contains("nothing was written in it yet"),
        "{message}"
    );
    assert!(hint.contains("`mergus versions`"), "{hint}");

    let place = machine.directory.join("raw");
    machine.files.create_dir_all(&place).unwrap();
    let kept: Vec<i64> = (0..4)
        .map(|id| machine.keep("prod", STORED, &[(id, id)]))
        .collect();
    machine.elsewhere("CREATE TABLE lake.main.notes AS SELECT 1 AS id");

    // The newest first, with who, what and the run of each one Mergus made.
    let versions = machine.versions(None, 20);
    let numbers: Vec<i64> = versions.iter().map(|it| it.number).collect();
    let last = kept[3] + 1;
    assert_eq!(numbers, [last, kept[3], kept[2], kept[1], kept[0]]);
    let said = |version: &Version| {
        [&version.reason, &version.by, &version.run_id].map(|it| it.clone().unwrap_or_default())
    };
    assert_eq!(said(&versions[0]), ["", "", ""]);
    assert_eq!(said(&versions[1]), ["results", "ana", "r1"]);
    assert_eq!(machine.versions(None, 2), versions[..2]);
    // Only those that changed a table, whichever of its tables they wrote.
    assert_eq!(
        machine.versions(Some("intermediate.orders"), 20),
        versions[1..]
    );
    assert_eq!(machine.versions(Some("main.notes"), 20), versions[..1]);
    assert_eq!(machine.versions(Some("raw.sales"), 20), []);

    // A number, the version in force at a time, and the last one of a day.
    let number = |number| machine.named(&VersionName::Number(number));
    let time = |nanos| machine.named(&VersionName::Instant(nanos));
    let day = |day: &str| machine.named(&VersionName::Day(day.to_owned()));
    assert_eq!(number(kept[1]), Ok(kept[1]));
    let at = |index: usize| versions[index].at.unix_nanos();
    assert_eq!(time(at(3)), Ok(kept[1]));
    assert_eq!(time(at(2) - 1), Ok(kept[1]));
    assert_eq!(time(RealClock::new().now().unix_nanos()), Ok(last));
    let zone = machine.view().unwrap().read.configuration.schedule();
    assert_eq!(day(&zone.day_of(at(0)).unwrap()), Ok(last));

    // This instant is not to come.
    let clock = SimClock::new(1, Timestamp::from_unix_nanos(at(0)), ClockFaults::default());
    let ports = CyclePorts {
        clock: &clock,
        ..machine.ports()
    };
    let (read, now) = (machine.view().unwrap().read, VersionName::Instant(at(0)));
    let found = version_at(&ports, &read, ("it", &now)).unwrap();
    assert_eq!(found.number, last);

    // One that never was: a number, a day without one, a time before them all, and one to come.
    let oldest = rfc3339(at(4));
    let hour = 3_600_000_000_000;
    for found in [
        number(last + 1),
        number(0),
        day("2001-02-03"),
        time(at(4) - 1),
        time(RealClock::new().now().unix_nanos() + hour),
    ] {
        let [code, message, _] = found.unwrap_err();
        assert_eq!(code, "MG-0518");
        assert_eq!(
            message,
            format!(
                "the store has no version `it`: the oldest one kept is {}, of {oldest}",
                kept[0]
            )
        );
    }

    // One that maintenance removed: neither it, nor the time when it was in force.
    let expire = format!(
        "CALL ducklake_expire_snapshots('lake', versions => [{}])",
        kept[2]
    );
    machine.elsewhere(Box::leak(expire.into_boxed_str()));
    assert!(number(kept[2]).is_err());
    assert!(time(at(2)).is_err());
    assert!(time(at(1) - 1).is_err());
    assert!(time(at(3)).is_err(), "the next one is gone");
    assert_eq!(time(at(1)), Ok(kept[3]));
    assert_eq!(time(at(4)), Ok(kept[0]));
}

#[test]
fn mg_req_0680_5_a_preview_reads_the_tables_of_a_version() {
    let Some(mut machine) = loaded() else {
        return;
    };
    let raw_only = machine.versions(None, 1)[0].number;
    let first = machine.keep("prod", STORED, &[(2, 20)]);
    sold(&machine, &["INSERT INTO sales VALUES (3, 30)"]);
    machine.run(&["+intermediate.cities"]);
    let second = machine.keep("prod", STORED, &[(1, 500), (2, 21)]);

    // A model that reads raw alone, with its code of now.
    machine.write("code/models/orders.sql", "SELECT id, amount FROM sales\n");
    let orders = |at| machine.rows_at("intermediate.orders", at).unwrap().len();
    assert_eq!(
        [orders(None), orders(Some(first)), orders(Some(second))],
        [3, 2, 3]
    );
    // One that reads a model reads its table of then: nothing computes it again.
    let cities = |at| machine.rows_at("intermediate.cities", Some(at));
    assert_eq!(cities(first).unwrap(), [["Cusco", "20"]]);
    let mut then = cities(second).unwrap();
    then.sort();
    assert_eq!(then, [["Cusco", "21"], ["Lima", "500"]]);
    // The result of one version is not kept for another.
    assert_eq!(cities(first).unwrap(), [["Cusco", "20"]]);

    // What was not there yet.
    let message = |model| machine.rows_at(model, Some(raw_only)).unwrap_err();
    assert_eq!(
        message("intermediate.cities"),
        format!("`intermediate.orders` was not there yet in version {raw_only} of the store")
    );
    let before = machine
        .versions(Some("raw.sales"), 20)
        .pop()
        .unwrap()
        .number
        - 1;
    if before > 0 {
        assert_eq!(
            machine
                .rows_at("intermediate.orders", Some(before))
                .unwrap_err(),
            format!("`raw.sales` was not there yet in version {before} of the store")
        );
    }
}

/// The table of an environment is read before that of `prod`, and never that of another one.
#[test]
fn mg_req_0680_5_an_environment_reads_its_own_table() {
    let Some(mut machine) = loaded() else {
        return;
    };
    let other = machine.keep("other", "orders__1a1b2c3d", &[(2, 7)]);
    let prod = machine.keep("prod", STORED, &[(2, 20)]);
    let own = machine.keep("staging", "orders__2a1b2c3d", &[(2, 22)]);
    machine.keep("prod", "orders__3a1b2c3d", &[(2, 23)]);
    let last = machine.keep("prod", STORED, &[(2, 24)]);
    let cities = |at| machine.rows_at("intermediate.cities", Some(at));
    assert!(cities(other).is_err());
    assert_eq!(cities(last).unwrap(), [["Cusco", "24"]]);
    machine.write(
        "code/project.toml",
        &SHOP[0].1.replace("dev-ana", "staging"),
    );
    machine.env = "staging";
    let cities = |at| machine.rows_at("intermediate.cities", Some(at));
    assert_eq!(cities(prod).unwrap(), [["Cusco", "20"]]);
    assert_eq!(cities(own).unwrap(), [["Cusco", "22"]]);
}

/// A gold table is the one its name gave then, although `mergus.stored` has a later row.
#[test]
fn mg_req_0680_5_a_gold_table_is_the_one_published_then() {
    let Some(machine) = loaded() else {
        return;
    };
    let totals = "pauta: 1\nname: gold.shop.totals\ninputs: {orders: intermediate.orders}\n\
                  code: {duckdb: totals.sql}\ncolumns: {id: int64, amount: int64}\n";
    machine.write("code/models/totals.model.yaml", totals);
    machine.write("code/models/totals.sql", "SELECT id, amount FROM orders\n");
    let read = "pauta: 1\nname: intermediate.read\ninputs: {totals: gold.shop.totals}\n\
                code: {duckdb: read.sql}\ncolumns: {amount: int64}\n";
    machine.write("code/models/read.model.yaml", read);
    machine.write("code/models/read.sql", "SELECT amount FROM totals\n");
    let mut store = machine.store();
    let batch = |amount: i64| {
        let amounts: ArrayRef = Arc::new(Int64Array::from(vec![amount]));
        let batch = RecordBatch::try_from_iter([("id", Arc::clone(&amounts)), ("amount", amounts)]);
        let batch = batch.unwrap();
        let schema = batch.schema();
        Box::new(RecordBatchIterator::new([Ok(batch)], schema))
    };
    store.write(GOLD[1], WriteMode::Replace, batch(5)).unwrap();
    store.name_table(GOLD[0], GOLD[1], None).unwrap();
    let named = store.commit().unwrap().as_str().parse().unwrap();
    assert_eq!(
        machine.rows_at("intermediate.read", Some(named)).unwrap(),
        [["5"]]
    );
}

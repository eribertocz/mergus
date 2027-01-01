//! `mergus mv` (MG-REQ-0387.4, MG-REQ-0390) on real files: what it asks and tells, and what stops
//! it, with the catalog in SQLite and in a PostgreSQL that needs no server.

use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{Database as _, DatabaseLocation, FileSystem as _, sql};
use mergus_project::work_folder;
use mergus_runtime::{Answer, Outcome};
use mergus_upkeep::hold_writers;

use crate::moving::machine::Machine;

/// A project that loads `raw.orders` and `raw.lines` and publishes the ids of the orders.
pub(crate) fn shop(name: &str) -> Option<Machine> {
    let machine = Machine::new(name)?;
    let root = machine.folder.join("shop");
    let database = RealDatabase::new(&machine.folder.join("cache"));
    let file = DatabaseLocation::File(root.join("shop.duckdb"));
    let mut session = database.connect(&file).unwrap();
    for statement in [
        sql!("CREATE TABLE orders AS SELECT i AS id FROM range(3) AS r(i)"),
        sql!("CREATE TABLE lines AS SELECT 1 AS id"),
    ] {
        session.execute(&statement, &[]).unwrap();
    }
    RealFileSystem
        .create_dir_all(&root.join("code/sources"))
        .unwrap();
    machine.write(
        "code/sources/erp.toml",
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"shop.duckdb\"\n\n\
         [tables.orders]\nkey = \"id\"\n\n[tables.lines]\nkey = \"id\"\n",
    );
    for table in ["orders", "lines"] {
        machine.write(
            &format!("code/sources/{table}.model.yaml"),
            &format!("pauta: 1\nname: raw.{table}\nexternal: true\ncolumns: {{id: int64}}\n"),
        );
    }
    machine.write("code/models/gold/shop/orders.model.yaml", READER);
    machine.write(
        "code/models/gold/shop/orders.sql",
        "SELECT id FROM orders\n",
    );
    Some(machine)
}

/// The model that reads the loaded table.
const READER: &str = "pauta: 1\nname: gold.shop.orders\ninputs: {orders: raw.orders}\n\
                      code: {duckdb: orders.sql}\ncolumns: {id: int64}\n";

const MOVED: &str = "mv raw.orders raw.sold --yes";

/// The text of the declaration of the model that reads the loaded table.
fn reader(machine: &Machine) -> String {
    let path = "shop/code/models/gold/shop/orders.model.yaml";
    String::from_utf8(RealFileSystem.read(&machine.folder.join(path)).unwrap()).unwrap()
}

/// The lines that a rename told, and whether it was done.
fn told(outcome: Option<&Outcome>) -> (Vec<String>, bool) {
    match outcome {
        Some(Outcome::TableRenamed { lines, renamed }) => {
            let lines = lines.iter().map(ToString::to_string).collect();
            (lines, renamed.is_some())
        }
        other => panic!("{other:?}"),
    }
}

/// MG-REQ-0390.2: it begins when the person confirms, and says before what it does.
#[test]
fn mg_req_0390_2_a_loaded_table_is_renamed_when_the_person_confirms() {
    let Some(mut machine) = shop("runtime-renames") else {
        return;
    };
    machine.runs("run");
    let would = machine.runs(&MOVED.replace("--yes", "--dry-run"));
    let (lines, done) = told(would.outcome.as_ref());
    assert!(
        !done && lines[0].starts_with("3 rows of `raw.orders`"),
        "{lines:?}"
    );
    let asked = MOVED.replace(" --yes", "");
    for answer in [Answer::Nothing, Answer::Text("shop".to_owned())] {
        machine.answer = answer;
        let refused = machine.does(&asked);
        assert_eq!(refused.diagnostics.len(), 1, "{refused:?}");
    }
    assert_eq!(reader(&machine), READER);
    machine.answer = Answer::Text("prod".to_owned());
    let done = machine.runs(&asked);
    assert!(told(done.outcome.as_ref()).1);
    assert_eq!(reader(&machine), READER.replace("raw.orders", "raw.sold"));
    let result = machine.result("table_renamed").unwrap();
    assert_eq!(
        (&result["rows"], &result["renamed"]),
        (&3.into(), &true.into())
    );
    machine.answer = Answer::Nothing;
    // A model has nothing to copy, and nobody is asked.
    machine.runs("run");
    machine.runs("mv gold.shop.orders gold.shop.Ventas");
    assert!(machine.result("table_renamed").is_some());
    machine.runs("validate");
    machine.runs("run");
}

/// What stops a rename leaves the project as it was: a name that is taken, one that no table has,
/// a run that is writing and another command.
#[test]
fn mg_req_0390_1_what_stops_a_rename_changes_nothing() {
    let Some(mut machine) = shop("runtime-not-renamed") else {
        return;
    };
    machine.runs("run");
    for words in [
        "mv raw.orders raw.lines --yes",
        "mv raw.missing raw.sold --yes",
        "mv raw.orders gold.sold --yes",
        "mv raw.orders orders --yes",
    ] {
        assert_eq!(machine.refused(words).0, "MG-0320", "{words}");
    }
    let work = work_folder(
        &machine.folder.join("cache/mergus"),
        &machine.folder.join("shop"),
    );
    let run = work.join("runs/another.lock");
    let held = RealFileSystem.lock(&run).unwrap().unwrap();
    machine.is_hurried = true;
    assert_eq!(machine.refused(MOVED).0, "MG-0320");
    drop(held);
    let held = hold_writers(&RealFileSystem, &work).unwrap().unwrap();
    assert_eq!(machine.refused(MOVED).0, "MG-0320");
    // What it would change is told all the same: nothing is written.
    machine.runs(&MOVED.replace("--yes", "--dry-run"));
    drop(held);
    machine.is_hurried = false;
    assert_eq!(reader(&machine), READER);
    machine.runs(MOVED);
}

/// With the catalog in a PostgreSQL the rows and the files take the name together too.
#[test]
fn mg_req_0390_a_table_of_a_store_in_a_server_is_renamed() {
    let Some(mut machine) = shop("runtime-renames-there") else {
        return;
    };
    RealFileSystem
        .create_dir_all(&machine.folder.join("shop/data"))
        .unwrap();
    machine.write(
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\ndata = \"data\"\ncatalog = { secret = \"lake\" }\n",
    );
    machine.runs("run");
    machine.runs(MOVED);
    assert_eq!(reader(&machine), READER.replace("raw.orders", "raw.sold"));
    let again = machine.runs("run");
    assert_eq!(again.exit_code, 0);
    let gone = machine.refused("mv raw.orders raw.other --yes");
    assert_eq!(gone.0, "MG-0320");
}

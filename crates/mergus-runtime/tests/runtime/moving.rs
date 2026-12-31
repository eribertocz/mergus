//! `mergus catalog move` and `mergus catalog open` (MG-REQ-0535, MG-REQ-0544.4) on real files, with
//! a PostgreSQL that needs no server.

pub(crate) mod machine;

use std::path::{Path, PathBuf};

use arrow::array::AsArray as _;
use arrow::datatypes::Int32Type;
use mergus_ports::real::RealFileSystem;
use mergus_ports::{
    Database as _, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, FileSystem as _, sql,
};
use mergus_project::work_folder;
use mergus_runtime::{Answer, Done, Outcome};
use mergus_upkeep::hold_writers;
use serde_json::json;

use crate::server::PASSWORD;
use machine::Machine;

const THERE: &str = "catalog move --to postgres --catalog-secret lake --yes";
const BACK: &str = "catalog move --to sqlite --yes";

/// How many former places a move kept; `None` when it moved nothing.
fn kept(done: &Done) -> Option<usize> {
    match done.outcome.as_ref().unwrap() {
        Outcome::CatalogMoved { lines, kept } => {
            assert_eq!(lines.is_empty(), kept.is_some() && lines.is_empty());
            kept.as_ref().map(Vec::len)
        }
        other => panic!("{other:?}"),
    }
}

/// MG-REQ-0535: the project goes to PostgreSQL and comes back, publishes on each side, and `doctor`
/// says what each move kept.
#[test]
fn mg_req_0535_a_project_goes_to_a_server_and_comes_back() {
    let Some(mut machine) = Machine::new("runtime-moves") else {
        return;
    };
    machine.runs("run");
    let before = machine.project();

    // What it would do, and nothing done.
    let would = machine.runs(&THERE.replace("--yes", "--dry-run"));
    assert_eq!(kept(&would), None);
    assert!(
        machine.result("catalog_move").is_some(),
        "{:?}",
        machine.events
    );
    assert_eq!(machine.project(), before);
    assert!(machine.server.schemas().is_empty());

    let there = machine.runs(THERE);
    assert_eq!(kept(&there), Some(2));
    assert!(machine.project().contains("{ secret = \"lake\" }"));
    assert_eq!(machine.server.schemas(), ["operations", "warehouse"]);
    assert_eq!(kept_folder(&machine.folder), 1);
    // It is there already.
    let stays = machine.runs(THERE);
    assert!(matches!(stays.outcome, Some(Outcome::CatalogStays)));
    machine.write(
        "code/models/gold/shop/orders.model.yaml",
        "pauta: 1\nname: gold.shop.orders\ncode: {duckdb: orders.sql}\ncolumns: {id: int32}\n",
    );
    machine.write("code/models/gold/shop/orders.sql", "SELECT 2 AS id\n");
    machine.runs("run");
    // Its history is there too (MG-REQ-0536.1).
    let local = machine
        .folder
        .join("shop/mergus/operations/operations.sqlite");
    assert!(!RealFileSystem.exists(&local).unwrap());
    let examined = machine.does("doctor");
    let told = format!("{:?}{:?}", examined.diagnostics, examined.outcome);
    assert!(told.contains("before"), "{told}");

    let back = machine.runs(BACK);
    assert_eq!(kept(&back), Some(2));
    assert!(!machine.project().contains("secret"));
    machine.runs("run");
    let stays = machine.runs(BACK);
    assert!(matches!(stays.outcome, Some(Outcome::CatalogStays)));
}

/// MG-REQ-0544.4: the lines that open the store, without the password.
#[test]
fn mg_req_0544_4_a_command_says_how_to_open_the_store() {
    let Some(mut machine) = Machine::new("runtime-opens") else {
        return;
    };
    for is_served in [false, true] {
        if is_served {
            let catalog = "name = \"shop\"\n[warehouse]\ndata = \"data\"\n\
                           catalog = { secret = \"lake\" }\n";
            machine.write("code/project.toml", catalog);
        }
        let opened = machine.runs("catalog open");
        let Some(Outcome::StoreOpens(opens)) = opened.outcome else {
            panic!("{:?}", opened.outcome);
        };
        assert_eq!(opens.server, is_served);
        assert_eq!(machine.result("store_open"), Some(&json!(opens)));
        let lines = opens.duckdb.concat();
        assert!(
            lines.contains("ATTACH") && !lines.contains(PASSWORD),
            "{lines}"
        );
    }
}

/// MG-REQ-0535.1 to MG-REQ-0535.4: what stops a move leaves the project as it was.
#[test]
fn mg_req_0535_a_move_that_cannot_be_changes_nothing() {
    let Some(mut machine) = Machine::new("runtime-stays") else {
        return;
    };
    machine.runs("run");
    let before = machine.project();
    // The secret of a server must be named, by a name.
    for words in [
        "catalog move --to postgres --yes",
        "catalog move --to postgres --catalog-secret host=db --yes",
    ] {
        let wrong = machine.does(words);
        assert_eq!(wrong.exit_code, 1, "{words}");
        assert_eq!(
            wrong.diagnostics[0].code, "MG-1301",
            "{:?}",
            wrong.diagnostics
        );
    }
    // A person who says no, and one who is not there.
    machine.answer = Answer::Text("no".to_owned());
    machine.does(&THERE.replace(" --yes", ""));
    machine.answer = Answer::Nothing;
    machine.does(&THERE.replace(" --yes", ""));
    assert_eq!(machine.project(), before);
    assert!(machine.server.schemas().is_empty());
    // A server that a person uses, one that does not answer, and one that takes no schema.
    machine.server.make("warehouse", None);
    machine.server.hold("warehouse");
    machine.refused(THERE);
    machine.server.forget("warehouse");
    machine.server.stop(true);
    machine.refused(THERE);
    machine.server.stop(false);
    machine.server.refuse("COMMENT ON SCHEMA");
    machine.refused(THERE);
    machine.server.allow_all();
    // Data in an object store is not moved here.
    let far = "name = \"shop\"\n[warehouse]\ndata = \"s3://company/sales\"\n";
    machine.write("code/project.toml", far);
    machine.refused(THERE);
    assert_eq!(machine.project(), far);
    // The catalog of a project whose text this command does not write is named by hand.
    machine.write("code/project.toml", &before);
    machine.runs(THERE);
    assert_eq!(kept_folder(&machine.folder), 1);
}

/// How many former catalogs the project in `folder` keeps.
fn kept_folder(folder: &Path) -> usize {
    let listed = RealFileSystem
        .list_dir(&folder.join("shop/warehouse"))
        .unwrap();
    let is_former = |path: &&PathBuf| {
        let path = path.display().to_string();
        path.contains(".before-") && path.ends_with(".sqlite")
    };
    listed.iter().filter(is_former).count()
}

/// MG-REQ-0535.3: a move that stopped once `project.toml` named the new catalog ends with the next
/// command, and one that waits for a run says so (MG-REQ-0535.1).
#[test]
fn mg_req_0535_3_a_move_that_stopped_is_ended() {
    let Some(mut machine) = Machine::new("runtime-ends") else {
        return;
    };
    machine.runs("run");
    let before = machine.project();
    machine.runs(THERE);
    let after = machine.project();
    machine.runs(BACK);
    // As it is when the former catalog could not be renamed.
    machine.server.refuse("RENAME TO");
    machine.write("code/project.toml", &before);
    machine.runs(THERE);
    assert_eq!(machine.project(), after);
    let left = machine.does(BACK);
    let [warning] = left.diagnostics.as_slice() else {
        panic!("{left:?}");
    };
    assert!(warning.warning && warning.code == "MG-0516", "{warning:?}");
    let told = warning.message.to_string();
    assert!(told.contains("uses its new catalog"), "{told}");
    assert!(!machine.project().contains("secret"));
    machine.server.allow_all();
    let ended = machine.runs(BACK);
    assert_eq!(kept(&ended), Some(2));
    machine.runs("run");
}

/// MG-REQ-0544.1: the name of a table follows a rollback.
#[test]
fn mg_req_0544_1_a_rollback_moves_the_names_back() {
    let Some(mut machine) = Machine::new("runtime-names") else {
        return;
    };
    let named = |machine: &Machine| {
        let folder = machine.folder.join("shop/warehouse");
        let store = DuckLakeCatalog {
            alias: "store".to_owned(),
            metadata: format!("sqlite:{}", folder.join("catalog.sqlite").display()),
            data_path: format!("{}/", folder.join("data").display()).replace('\\', "/"),
            encrypted: false,
            writer: None,
        };
        let mut session = machine.server.connect(&DatabaseLocation::InMemory).unwrap();
        session
            .attach_ducklake(&store, &DuckLakeAccess::default())
            .unwrap();
        let query = sql!("SELECT id FROM store.gold.\"shop.orders\"");
        let rows = session.query_arrow(&query, &[]).unwrap();
        rows[0].column(0).as_primitive::<Int32Type>().value(0)
    };
    machine.runs("run");
    machine.write("code/models/gold/shop/orders.sql", "SELECT 2 AS id\n");
    machine.runs("run");
    assert_eq!(named(&machine), 2);
    machine.runs("rollback prod --yes");
    assert_eq!(named(&machine), 1);
}

/// MG-REQ-0535.1: a run waits for a move, and does not go on with a catalog that is a former one.
#[test]
fn mg_req_0535_1_a_run_does_not_go_on_while_the_catalog_moves() {
    let Some(mut machine) = Machine::new("runtime-waits") else {
        return;
    };
    let work = work_folder(
        &machine.folder.join("cache/mergus"),
        &machine.folder.join("shop"),
    );
    let held = hold_writers(&RealFileSystem, &work).unwrap().unwrap();
    machine.is_hurried = true;
    let (code, told) = machine.refused("run");
    assert_eq!(code, "MG-0515", "{told}");
    machine.is_hurried = false;
    drop(held);
    machine.runs("run");
}

/// MG-REQ-0194: DuckDB reads the whole file of an extension to check it at each load, so a command
/// loads each one as few times as the databases that it has open at once.
#[test]
fn mg_req_0194_a_run_loads_an_extension_a_few_times() {
    let Some(mut machine) = Machine::new("runtime-loads") else {
        return;
    };
    let mut loads = Vec::new();
    for _ in 0..2 {
        machine.server.next_command();
        machine.runs("run");
        loads.push(machine.server.loads());
    }
    // The store needs `sqlite` and `ducklake`, and operations, when they are open at the same time,
    // `sqlite` once more. Here the first run has them open one after the other.
    assert_eq!(loads, [2, 3]);
}

/// MG-REQ-1541.1: a command that only reads marks no state, nor one that says what it would do.
#[test]
fn mg_req_1541_1_a_command_that_writes_nothing_marks_no_state() {
    let Some(mut machine) = Machine::new("runtime-unmarked") else {
        return;
    };
    let marker = machine
        .folder
        .join("shop/mergus/published/catalog/state_version");
    for words in ["status", "run --dry-run", "clean --dry-run"] {
        machine.does(words);
        assert!(!RealFileSystem.exists(&marker).unwrap(), "{words}");
    }
    machine.runs("run");
    assert!(RealFileSystem.exists(&marker).unwrap());
}

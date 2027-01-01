//! `mergus declare` (MG-REQ-0609) on real files: what it shows, what it asks and when it writes.

use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{Database as _, DatabaseLocation, FileSystem as _, sql};
use mergus_runtime::{Answer, Done, Outcome};

use crate::moving::machine::Machine;
use crate::renaming::shop;

const ORDERS: &str = "code/sources/orders.model.yaml";
const SALES: &str = "code/models/gold/shop/sales.model.yaml";

/// The text of the file at `path` of the project; empty when it is not there.
fn text(machine: &Machine, path: &str) -> String {
    let bytes = RealFileSystem.read(&machine.folder.join("shop").join(path));
    String::from_utf8(bytes.unwrap_or_default()).unwrap()
}

/// What `done` told, and whether it wrote.
fn told(done: &Done) -> (String, bool) {
    match &done.outcome {
        Some(Outcome::Declared { lines, written }) => {
            let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
            (lines.join("\n"), *written)
        }
        other => panic!("{other:?}"),
    }
}

/// MG-REQ-0609.5: the lines of a declaration that exists are shown, and change when the person
/// says so and only then.
#[test]
fn mg_req_0609_5_a_declaration_changes_when_the_person_confirms() {
    let Some(mut machine) = shop("runtime-declares") else {
        return;
    };
    machine.runs("run");
    let root = machine.folder.join("shop");
    let source = DatabaseLocation::File(root.join("shop.duckdb"));
    let mut session = RealDatabase::new(&machine.folder.join("cache"))
        .connect(&source)
        .unwrap();
    session
        .execute(&sql!("ALTER TABLE orders ADD COLUMN city VARCHAR"), &[])
        .unwrap();
    drop(session);
    machine.does("run");
    let own = text(&machine, ORDERS);
    let (lines, written) = told(&machine.runs("declare raw.orders --dry-run"));
    assert!(lines.contains("city: string") && !written, "{lines}");

    // Nobody answers, or not what it asks: the lines were shown, and nothing changed.
    for answer in [Answer::Nothing, Answer::Text("no".to_owned())] {
        machine.answer = answer;
        machine.refused("declare raw.orders");
        assert_eq!(text(&machine, ORDERS), own);
    }
    // Who was asked saw them, and nobody else did.
    machine.answer = Answer::Text("no".to_owned());
    assert!(machine.does("declare raw.orders").outcome.is_none());
    machine.answer = Answer::Nothing;
    let done = machine.does("declare raw.orders");
    let (shown, written) = told(&done);
    assert_eq!((shown, written), (lines, false));

    machine.answer = Answer::Text("prod".to_owned());
    let (_, written) = told(&machine.runs("declare raw.orders"));
    assert!(written);
    assert!(text(&machine, ORDERS).contains("city: string"));
    let (_, written) = told(&machine.runs("declare raw.orders --yes"));
    assert!(!written, "nothing more is known");
}

/// MG-REQ-0609.4: the load of a table that a model reads writes the declaration that it has not, and
/// the run goes on with it.
#[test]
fn mg_req_0609_4_the_first_load_writes_the_declaration() {
    let Some(mut machine) = shop("runtime-first-declares") else {
        return;
    };
    let orders = machine.folder.join("shop").join(ORDERS);
    for words in ["run", "load"] {
        RealFileSystem.remove_file(&orders).unwrap();
        let done = machine.runs(words);
        assert!(text(&machine, ORDERS).contains("id: int64"), "{words}");
        if words == "run" {
            assert!(matches!(
                done.outcome,
                Some(Outcome::Ran { computed: 1, .. })
            ));
        }
    }
}

/// MG-REQ-0756.1: when one table cannot be loaded, the declaration that another gets does not make
/// the run go on.
#[test]
fn mg_req_0756_1_a_load_that_fails_stops_the_run_after_the_others() {
    let Some(mut machine) = shop("runtime-declares-and-fails") else {
        return;
    };
    let root = machine.folder.join("shop");
    RealFileSystem.remove_file(&root.join(ORDERS)).unwrap();
    let source = DatabaseLocation::File(root.join("shop.duckdb"));
    let mut session = RealDatabase::new(&machine.folder.join("cache"))
        .connect(&source)
        .unwrap();
    session.execute(&sql!("DROP TABLE lines"), &[]).unwrap();
    drop(session);
    let done = machine.does("run");
    assert!(text(&machine, ORDERS).contains("id: int64"));
    assert!(
        !matches!(done.outcome, Some(Outcome::Ran { .. })),
        "{done:?}"
    );
    let told = format!("{:?}", done.diagnostics);
    assert!(told.contains("lines"), "{told}");
}

/// MG-REQ-0609.1: the person says which of two tables a name is; without an answer it is an error.
#[test]
fn mg_req_0609_1_the_person_says_which_table_a_name_is() {
    let Some(mut machine) = shop("runtime-declare-asks") else {
        return;
    };
    machine.runs("run");
    machine.write("code/models/gold/shop/sales.sql", "SELECT id FROM orders");
    let declare = "declare code/models/gold/shop/sales.sql";
    for answer in [Answer::Nothing, Answer::Text("raw.lines".to_owned())] {
        machine.answer = answer;
        let (code, said) = machine.refused(declare);
        assert_eq!(code, "MG-0664", "{said}");
        assert!(said.contains("`gold.shop.orders`, `raw.orders`"), "{said}");
        assert_eq!(text(&machine, SALES), "");
    }
    machine.answer = Answer::Cancelled;
    assert_eq!(machine.does(declare).exit_code, 7);
    machine.answer = Answer::Text(" RAW.Orders ".to_owned());
    let (_, written) = told(&machine.runs(declare));
    assert!(written);
    assert!(text(&machine, SALES).contains("  orders: raw.orders\n"));
}

/// MG-REQ-0609.6: a connection that says something wrong is told before anything is drafted.
#[test]
fn mg_req_0609_6_a_broken_connection_is_told() {
    let Some(mut machine) = shop("runtime-declare-broken") else {
        return;
    };
    machine.write("code/sources/erp.toml", "kind = \"nothing\"\n");
    let (code, said) = machine.refused("declare raw.orders");
    assert!(code.starts_with("MG-03"), "{code}: {said}");
}

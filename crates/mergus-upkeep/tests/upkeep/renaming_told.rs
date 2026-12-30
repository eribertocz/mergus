//! MG-REQ-0390: what is told of a rename before anything changes, and what stops it. The tests skip
//! as those of [`crate::renaming`] do.

use mergus_ports::FileSystem as _;
use mergus_ports::real::RealFileSystem;
use mergus_upkeep::{NOT_RENAMED, RenameTold, Renaming, RenamingError, RowsCopied};

use crate::ending::Ending;
use crate::moving::{database, side};
use crate::renaming::{SOURCE, loaded, plan, project, renamed, state};

/// MG-REQ-0390.2: how many rows are copied is known before, and a name that the store has is not
/// taken from it.
#[test]
fn mg_req_0390_2_what_is_copied_is_told_before() {
    let Some(database) = database() else { return };
    let root = project(&database, "told");
    let before = state(&database, &root);
    let catalog = side(&root, "old").store;
    let renaming = Renaming {
        files: &RealFileSystem,
        root: &root,
        store: Some((&database, &catalog)),
    };
    let copied = RowsCopied {
        rows: 42,
        changes: 60,
    };
    assert_eq!(renaming.rows("raw.orders", "raw.sold").unwrap(), copied);
    // The other case of one name is no other table.
    assert_eq!(renaming.rows("raw.orders", "raw.ORDERS").unwrap(), copied);
    let none = renaming.rows("raw.missing", "raw.sold").unwrap();
    assert_eq!(none, RowsCopied::default());
    let taken = renaming.rows("raw.orders", "raw.lines").unwrap_err();
    assert!(matches!(&taken, RenamingError::Taken { name } if name == "raw.lines"));
    assert_eq!(taken.diagnostic().code, NOT_RENAMED);
    assert_eq!(state(&database, &root), before);
}

/// MG-REQ-0390.2: the person reads what is copied, who reads the table and each line that changes.
#[test]
fn mg_req_0390_2_what_changes_is_told_before() {
    let Some(database) = database() else { return };
    let root = project(&database, "lines");
    let copied = RowsCopied {
        rows: 42,
        changes: 60,
    };
    let rename = plan(&root, "raw.orders", "raw.sold");
    let told = RenameTold {
        names: ("raw.orders", "raw.sold"),
        rename: &rename,
    };
    let lines: Vec<_> = told
        .lines(Some(copied))
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        lines[..3],
        [
            "42 rows of `raw.orders` and 60 of its changes are copied to `raw.sold`",
            "the earlier versions of the table are no longer seen by its new name",
            "models that read it: gold.sales.ids",
        ]
    );
    assert!(
        lines.contains(&"  -   orders: raw.orders".to_owned()),
        "{lines:?}"
    );
    assert!(
        lines.contains(&"  +   orders: raw.sold".to_owned()),
        "{lines:?}"
    );
    let result = told.result(copied, false);
    assert_eq!(
        (result.rows, result.changes, result.renamed),
        (42, 60, false)
    );
    assert_eq!(result.lines.len(), rename.lines.len());
}

/// A file that changed since the person was told stops the rename before anything does.
#[test]
fn mg_req_0390_1_a_file_that_changed_meanwhile_stops_the_rename() {
    let Some(database) = database() else { return };
    let root = project(&database, "meanwhile");
    let rename = plan(&root, "raw.orders", "raw.sold");
    let source = root.join("code/sources/shop.toml");
    let text = format!("{SOURCE}# mine\n");
    RealFileSystem.write(&source, text.as_bytes()).unwrap();
    let before = state(&database, &root);
    let done = renamed((&RealFileSystem, &database), &root, ("raw.sold", &rename));
    let error = done.unwrap_err();
    assert!(matches!(&error, RenamingError::Changed { path } if path == "code/sources/shop.toml"));
    assert_eq!(state(&database, &root), before);
}

/// The command that finds a rename that stopped ends it and asks to be run again.
#[test]
fn mg_req_0390_1_a_rename_that_stopped_is_told_by_the_next_command() {
    let Some(database) = database() else { return };
    let root = project(&database, "next");
    let rename = plan(&root, "raw.orders", "raw.sold");
    // The folder and the file of what changes are there, and the program ends.
    let files = Ending::after(4);
    renamed((&files, &database), &root, ("raw.sold", &rename)).unwrap_err();
    let catalog = side(&root, "old").store;
    let renaming = Renaming {
        files: &RealFileSystem,
        root: &root,
        store: Some((&database, &catalog)),
    };
    let told = renaming.unfinished().unwrap();
    assert_eq!(told.code, NOT_RENAMED);
    assert!(told.message.to_string().contains("run the command again"));
    assert!(renaming.unfinished().is_none());
    assert_eq!(loaded(&database, &root).len(), 3);
}

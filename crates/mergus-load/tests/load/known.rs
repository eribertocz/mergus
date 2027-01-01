//! What is known of a loaded table for the draft of its declaration (MG-REQ-0609.4): on a store that
//! holds its loads, and in a source that is read in place.

use std::collections::BTreeSet;
use std::path::Path;

use mergus_load::{Attach, KnownTable, Loadable, SqlCatalog, known_tables};
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{Environment as _, FileSystem as _};
use mergus_project::read_configuration;

use crate::encryption::{loaded, store};
use crate::incremental::fixture;
use crate::raw::on_disk::extension_unavailable;

/// Two connections: `app`, whose `notes` are loaded, and `erp`, which is read in place.
const FILES: [(&str, &str); 3] = [
    ("code/project.toml", "name = \"shop\"\n"),
    (
        "code/sources/app.toml",
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"app.duckdb\"\n\n\
         [tables.notes]\nkey = \"id\"\n\n[tables.never]\n\n[pii]\n\
         \"notes.text\" = { allow = true, reason = \"they are public\" }\n\
         \"notes.id\" = { none = true, reason = \"a number\" }\n",
    ),
    (
        "code/sources/erp.toml",
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"erp.duckdb\"\nraw = false\n\n\
         [tables.sales]\nkey = \"sale_id\"\n",
    ),
];

/// What is known of `tables` in the project at `root`, whose loads are in `store`.
fn known(
    (database, store): (&RealDatabase, Option<&SqlCatalog>),
    root: &Path,
    tables: &[&str],
) -> Vec<KnownTable> {
    let configuration = read_configuration(&RealFileSystem, root).unwrap();
    let project = Loadable {
        root,
        configuration: &configuration,
        seeds: &[],
    };
    let tables: BTreeSet<String> = tables.iter().map(|name| (*name).to_owned()).collect();
    let attach: &mut Attach<'_> = &mut |source, _| {
        assert_eq!(source.name, "erp");
        let columns = ["sale_id", "amount"];
        Ok(fixture::attach(
            &[],
            None,
            mergus_source::DEFAULT_OVERLAP,
            &columns,
        ))
    };
    known_tables((database, store), project, &tables, "prod", attach).unwrap()
}

/// The names of the columns of `table`.
fn columns(table: &KnownTable) -> Vec<&str> {
    table.columns.iter().map(|it| it.name.as_str()).collect()
}

// size: one project: what its store holds, and what is read in place
#[test]
fn mg_req_0609_4_what_is_known_of_a_loaded_table() {
    let in_ci = RealEnvironment.var("CI").is_some();
    let Some(cache) = RealEnvironment.cache_dir() else {
        assert!(!in_ci, "no user cache directory in CI");
        return;
    };
    let database = RealDatabase::new(&cache);
    let root = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-known");
    for (path, text) in FILES {
        let path = root.join(path);
        RealFileSystem
            .create_dir_all(path.parent().unwrap())
            .unwrap();
        RealFileSystem.write(&path, text.as_bytes()).unwrap();
    }
    if let Err(error) = loaded(&database, &root, false) {
        assert!(extension_unavailable(&error) && !in_ci, "{error}");
        return;
    }
    let store = store(&root, false);
    let of = |store, tables: &[&str]| known((&database, store), &root, tables);

    let all = of(
        Some(&store),
        &["raw.notes", "raw.notes__changes", "raw.never", "raw.none"],
    );
    let names: Vec<&str> = all.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(names, ["raw.notes", "raw.notes__changes"]);
    let [current, changes] = &all[..] else {
        panic!("{all:?}");
    };
    // Only the changes say what Mergus adds to raw, and have a key more than once.
    assert_eq!(columns(current), ["id", "text"]);
    assert_eq!(current.columns[0].data_type, "BIGINT");
    assert_eq!(current.key, ["id"]);
    assert!(columns(changes).contains(&"_load_id"), "{changes:?}");
    assert!(changes.key.is_empty());
    assert_eq!(
        (&current.personal, &changes.personal),
        (&vec!["text".to_owned()], &vec!["text".to_owned()])
    );

    // Only what is asked; and a store that was never written has none.
    assert_eq!(of(Some(&store), &["raw.notes"]), all[..1]);
    assert!(of(None, &["raw.notes"]).is_empty());
    let [sales] = &of(None, &["raw.sales"])[..] else {
        panic!("the source has it");
    };
    assert_eq!(sales.name, "raw.sales");
    assert_eq!(
        (columns(sales), &sales.key[..]),
        (vec!["sale_id", "amount"], &["sale_id".to_owned()][..])
    );
    assert!(sales.personal.is_empty());
}

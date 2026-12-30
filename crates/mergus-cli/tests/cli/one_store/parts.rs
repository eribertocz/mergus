//! The four parts of a project: where each may be, what a run writes in them, and the work that is
//! in none of them.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;

use super::{done, files, ran, refused, shop, told};
use crate::new_rows_run::{can_publish, gold_rows};
use crate::support::{work_of, write};

/// The names in `folder`, sorted.
fn names(folder: &Path) -> Vec<String> {
    let entries = RealFileSystem.list_dir(folder).unwrap();
    let mut names: Vec<_> = entries
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// `[warehouse]` and `[files]` of a project whose places are in `base`, with spaces in their names.
fn elsewhere(base: &Path) -> String {
    let place = |name: &str| base.join(name).display().to_string().replace('\\', "/");
    format!(
        "[warehouse]\nlocation = \"{}\"\ndata = \"{}\"\n\n[files]\nlocation = \"{}\"\n",
        place("the store"),
        place("the data"),
        place("the files")
    )
}

/// MG-REQ-0538: with no key the store is in `warehouse/` and the rest in `mergus/`, and no run
/// writes in `code/`.
#[test]
fn mg_req_0538_project_has_four_parts() {
    if !can_publish() {
        return;
    }
    let root = shop("four-parts", "");
    let code = files(&root.join("code"));
    // From a folder inside the project, and from one outside it with its folder named.
    done(&root.join("code/models"), &["run"]);
    let folder = root.display().to_string();
    done(root.parent().unwrap(), &["run", "--project", &folder]);
    assert_eq!(files(&root.join("code")), code);
    // `files/` is optional, and nothing was put in it.
    assert_eq!(names(&root), ["code", "mergus", "shop.duckdb", "warehouse"]);
    assert_eq!(names(&root.join("warehouse")), ["catalog.sqlite", "data"]);
    assert_eq!(names(&root.join("mergus")), ["operations", "published"]);

    // No part can be in `code/`.
    let inside = shop("four-parts-inside", "[files]\nlocation = \"code/files\"\n");
    let errors = refused(&inside, &["validate"]);
    assert_eq!(errors[0].0, "MG-0514", "{errors:?}");
}

/// MG-REQ-0538.3 and MG-REQ-0538.4: each part may be in another place, which is of one project.
#[test]
fn mg_req_0538_each_part_may_be_elsewhere() {
    if !can_publish() {
        return;
    }
    let root = shop("four-parts-elsewhere", "");
    let base = root.with_file_name("places of the company");
    let toml = elsewhere(&base);
    super::add(&root, &toml);
    let code = files(&root.join("code"));
    done(&root, &["run"]);
    assert_eq!(files(&root.join("code")), code);
    assert_eq!(names(&root), ["code", "mergus", "shop.duckdb"]);
    assert_eq!(names(&base), ["the data", "the files", "the store"]);
    assert_eq!(names(&base.join("the store")), ["catalog.sqlite"]);
    let data = names(&base.join("the data"));
    for part in ["gold", "intermediate", "published", "raw"] {
        assert!(data.iter().any(|name| name == part), "{part}: {data:?}");
    }
    assert_eq!(gold_rows(&root).len(), 200);

    // Another project is told whose the place is, and writes nothing.
    let other = shop("four-parts-other", "");
    let path = other.join("code/project.toml");
    let text = String::from_utf8(RealFileSystem.read(&path).unwrap()).unwrap();
    write(
        &path,
        &[&text.replace("\"sales\"", "\"tills\""), "\n", &toml].concat(),
    );
    let before = files(&base);
    let errors = refused(&other, &["run"]);
    assert!(!errors.is_empty());
    for (code, message) in &errors {
        assert_eq!(code, "MG-0513", "{errors:?}");
        assert!(message.contains("sales"), "{message}");
    }
    assert_eq!(files(&base), before);
}

/// MG-REQ-0538.4: a place where Mergus cannot write is refused before anything runs.
#[test]
fn mg_req_0538_4_a_place_that_cannot_be_written_is_refused() {
    if !can_publish() {
        return;
    }
    let root = shop(
        "four-parts-closed",
        "[warehouse]\ndata = \"../taken/data\"\n",
    );
    // A file is where the folder should be.
    write(&root.with_file_name("taken"), "a file");
    let errors = refused(&root, &["run"]);
    assert_eq!(errors[0].0, "MG-0514", "{errors:?}");
    assert!(!RealFileSystem.exists(&root.join("warehouse/data")).unwrap());
}

/// MG-REQ-0540: what a run works with is in the cache folder of the user, and deleting it loses no
/// table and no history.
#[test]
fn mg_req_0540_work_outside_the_project() {
    if !can_publish() {
        return;
    }
    let root = shop("work-outside", "[cache]\nlocation = \"../the cache\"\n");
    done(&root, &["run"]);
    let cache = root.join("../the cache");
    let work = work_of(&root);
    assert!(work.starts_with(cache.join("work")), "{}", work.display());
    assert!(names(&work).contains(&"candidates".to_owned()));
    assert!(!RealFileSystem.exists(&root.join(".mergus")).unwrap());
    assert_eq!(names(&root), ["code", "mergus", "shop.duckdb", "warehouse"]);

    let rows = gold_rows(&root);
    let (mergus, warehouse) = (root.join("mergus"), root.join("warehouse"));
    let kept = (
        files(&mergus.join("published")),
        files(&warehouse.join("data")),
    );
    RealFileSystem.remove_dir_all(&cache.join("work")).unwrap();
    let (events, code, stderr) = ran(&root, &["status"]);
    assert_eq!(code, Some(0), "{events:#?}\n{stderr}");
    assert_eq!(told(&events, "error"), []);
    done(&root, &["audit", "verify"]);
    assert_eq!(
        (
            files(&mergus.join("published")),
            files(&warehouse.join("data"))
        ),
        kept
    );
    done(&root, &["run"]);
    assert_eq!(gold_rows(&root), rows);
}

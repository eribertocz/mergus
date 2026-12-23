//! The work of freshness grows with the project (MG-REQ-1355).

use std::cell::Cell;
use std::fmt::Write as _;
use std::path::Path;

use mergus_ports::FileSystem as _;
use mergus_ports::real::RealSqlParser;
use mergus_sim::SimFileSystem;

use super::{Lineage, fresh_tables, fresh_without_raw, published_names};
use crate::{ReadPorts, ReadProject, read_project};

thread_local! {
    /// The models and dependencies looked at by this test (MG-REQ-1355.4).
    static VISITS: Cell<usize> = const { Cell::new(0) };
}

/// Counts `more` models or dependencies looked at.
pub(super) fn visit(more: usize) {
    VISITS.set(VISITS.get() + more);
}

/// The project of `count` models, model `at` reading `inputs(at)`: every second one is gold, and
/// half of the gold ones have `fresh`.
fn project(count: usize, inputs: impl Fn(usize) -> Vec<String>) -> ReadProject {
    let files = SimFileSystem::new();
    let write = |path: &str, text: &str| {
        let path = Path::new("/p").join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    };
    write("project.toml", "name = \"sales\"\n");
    write(
        "sources/erp.toml",
        "kind = \"database\"\nconnection = \"secret:erp\"\n[tables.orders]\n[tables.items]\n",
    );
    let mut options = String::new();
    for at in 0..count {
        let reads: Vec<String> = inputs(at)
            .into_iter()
            .enumerate()
            .map(|(alias, input)| format!("(SELECT 1 FROM {input} AS i{alias})"))
            .collect();
        let folder = if at % 2 == 0 {
            "models/gold/sales"
        } else {
            "models"
        };
        write(
            &format!("{folder}/{}.sql", name(at)),
            // sql: identifiers quoted by name, whose names need no quotes: letters, digits and `_`
            &format!("SELECT {} AS n", reads.join(" + ")),
        );
        if at % 4 == 0 {
            writeln!(options, "[{}]\nfresh = \"6h\"", name(at)).unwrap();
        }
    }
    write("models/gold/sales/mergus.toml", &options);
    let parser = RealSqlParser::new();
    let ports = ReadPorts {
        files: &files,
        parser: &parser,
        python: None,
        database: None,
    };
    read_project(&ports, Path::new("/p")).unwrap()
}

/// The name of the model `at`.
fn name(at: usize) -> String {
    format!("m{at:04}")
}

/// Each model reads the one before; the first reads a raw table.
fn chain(at: usize) -> Vec<String> {
    vec![at.checked_sub(1).map_or("raw.erp__orders".to_owned(), name)]
}

/// Each model reads a raw table and the first model.
fn wide(at: usize) -> Vec<String> {
    let first = if at == 0 {
        "raw.erp__items".to_owned()
    } else {
        name(0)
    };
    vec!["raw.erp__orders".to_owned(), first]
}

/// Models in layers of 10, each reading two of the layer before.
fn layered(at: usize) -> Vec<String> {
    match at.checked_sub(10) {
        Some(above) => vec![name(above), name(above / 10 * 10 + (above + 1) % 10)],
        None => vec!["raw.erp__orders".to_owned(), "raw.erp__items".to_owned()],
    }
}

/// The models and dependencies that `validate`, the scheduler and stage 6 look at in `read`.
fn visits(read: &ReadProject) -> usize {
    VISITS.set(0);
    let tables = fresh_tables(read);
    assert_eq!(tables.len(), read.models.len() / 4);
    assert!(fresh_without_raw(read).is_empty());
    let (lineage, gold) = (Lineage::new(read), published_names(read));
    assert_eq!(gold.len(), read.models.len() / 2);
    assert!(gold.keys().all(|name| !lineage.raw(name).is_empty()));
    VISITS.get()
}

#[test]
fn mg_req_1355_work_grows_with_the_change_in_freshness() {
    for shape in [chain, wide, layered] {
        let (small, large) = (visits(&project(40, shape)), visits(&project(160, shape)));
        assert!(large <= 4 * small, "{small} visits, then {large}");
    }
}

//! The work of freshness grows with the project (MG-REQ-1355).

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use mergus_cycle::{ReadPorts, read_project};
use mergus_ports::real::RealSqlParser;
use mergus_ports::{FileSystem as _, SqlText, quote_identifier, quote_qualified, sql};
use mergus_project::ReadProject;
use mergus_sim::SimFileSystem;

use super::{Lineage, fresh_tables, fresh_without_raw, published_names};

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
    write("code/project.toml", "name = \"sales\"\n");
    write(
        "code/sources/erp.toml",
        "kind = \"database\"\nconnection = { secret = \"erp\" }\n[tables.orders]\n[tables.items]\n",
    );
    let mut options = String::new();
    for at in 0..count {
        let reads = inputs(at).into_iter().enumerate().map(|(alias, input)| {
            sql!(
                "(SELECT 1 FROM {input} AS {alias})",
                input = quote_qualified(&input.split('.').collect::<Vec<_>>()),
                alias = quote_identifier(&format!("i{alias}"))
            )
        });
        let reads = SqlText::join(reads, &sql!(" + "));
        let folder = if at % 2 == 0 {
            "code/models/gold/sales"
        } else {
            "code/models"
        };
        write(
            &format!("{folder}/{}.sql", name(at)),
            sql!("SELECT {reads} AS n", reads).as_str(),
        );
        if at % 4 == 0 {
            writeln!(options, "[{}]\nfresh = \"6 hours\"", name(at)).unwrap();
        }
    }
    write("code/models/gold/sales/mergus.toml", &options);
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

/// Models that read raw tables, each other and a `.py` model `py` whose inputs are unknown.
#[test]
fn mg_req_1355_one_walk_finds_what_each_model_reaches() {
    let reads: Vec<(&str, Vec<String>)> = [
        ("one", vec!["raw.erp__a"]),
        ("two", vec!["raw.erp__b", "raw.erp__c"]),
        ("both", vec!["one", "two", "raw.erp__a"]),
        ("wider", vec!["one", "both"]),
        ("after", vec!["both", "one"]),
        ("py", vec![]),
        ("last", vec!["py", "one"]),
    ]
    .into_iter()
    .map(|(name, inputs)| (name, inputs.into_iter().map(str::to_owned).collect()))
    .collect();
    let inputs: BTreeMap<&str, &[String]> = reads
        .iter()
        .map(|(name, inputs)| (*name, inputs.as_slice()))
        .collect();
    let unread = BTreeSet::from(["py".to_owned()]);
    let copied = BTreeSet::from(["erp".to_owned()]);
    let lineage = Lineage::of(inputs, BTreeMap::new(), &copied, &unread);
    let raw = |model: &str| -> Vec<String> {
        let raw = lineage.raw(model);
        raw.iter().map(|(_, table)| table.clone()).collect()
    };
    assert_eq!(raw("one"), ["a"]);
    assert_eq!(raw("two"), ["b", "c"]);
    for model in ["both", "wider", "after"] {
        assert_eq!(raw(model), ["a", "b", "c"], "{model}");
        // The same tables are held once, whatever the number of models.
        assert!(
            Arc::ptr_eq(&lineage.raw(model), &lineage.raw("both")),
            "{model}"
        );
    }
    assert_eq!(raw("last"), ["a"]);
    let known = |model| lineage.is_known(model);
    assert!(known("wider") && known("never seen"));
    assert!(!known("py") && !known("last"));
}

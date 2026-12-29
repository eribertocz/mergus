//! MG-REQ-1355: the work of a command grows with the project, counted on two sizes.

use std::collections::BTreeSet;
use std::path::Path;

use mergus_ports::real::RealSqlParser;
use mergus_ports::{FileSystem as _, quote_identifier, sql};
use mergus_sim::SimFileSystem;

use super::{VISITS, select};
use crate::{ReadPorts, read_project};

/// The name of the model `at`.
fn name(at: usize) -> String {
    format!("m{at:04}")
}

/// Each model reads the one before.
fn chain(at: usize) -> Vec<usize> {
    at.checked_sub(1).into_iter().collect()
}

/// Each model reads the first one.
fn wide(at: usize) -> Vec<usize> {
    (at > 0).then_some(0).into_iter().collect()
}

/// Models in layers of 4, each reading two of the layer before.
fn layered(at: usize) -> Vec<usize> {
    match at.checked_sub(4) {
        Some(above) => vec![above, above / 4 * 4 + (above + 1) % 4],
        None => Vec::new(),
    }
}

/// The files of a project of `count` models, the model `at` reading those of `inputs`.
fn files(count: usize, inputs: fn(usize) -> Vec<usize>) -> Vec<(String, String)> {
    let mut files = vec![(
        "code/project.toml".to_owned(),
        "name = \"shop\"\n".to_owned(),
    )];
    for at in 0..count {
        let mut sum = sql!("1");
        for input in inputs(at) {
            let input = quote_identifier(&name(input));
            sum.push(&sql!(" + (SELECT max(n) FROM {input})", input));
        }
        let query = sql!("SELECT {sum} AS n\n", sum);
        files.push((format!("code/models/{}.sql", name(at)), query.into()));
    }
    files
}

/// The models and dependencies looked at to select the first 10 of `count` models with their
/// downstream, or the last 10 with their upstream, and how many models are selected.
fn selected(count: usize, inputs: fn(usize) -> Vec<usize>, last: bool) -> (usize, usize) {
    let project = SimFileSystem::new();
    let root = Path::new("/work/shop");
    for (path, text) in files(count, inputs) {
        let path = root.join(path);
        project.create_dir_all(path.parent().unwrap()).unwrap();
        project.write(&path, text.as_bytes()).unwrap();
    }
    let ports = ReadPorts {
        files: &project,
        parser: &RealSqlParser::new(),
        python: None,
        database: None,
    };
    let read = read_project(&ports, root).unwrap();
    let words: Vec<String> = match last {
        true => (count - 10..count)
            .map(|at| format!("+{}", name(at)))
            .collect(),
        false => (0..10).map(|at| format!("{}+", name(at))).collect(),
    };
    VISITS.set(0);
    let found = select(&read, &[&words.join(" ")], None, &BTreeSet::new()).unwrap();
    (VISITS.get(), found.len())
}

#[test]
fn mg_req_1355_work_grows_with_the_change_in_a_selection() {
    for shape in [chain, wide, layered] {
        for last in [false, true] {
            let ((small, _), (large, found)) =
                (selected(40, shape, last), selected(160, shape, last));
            assert!(found > 10);
            // Each of the 10 walks starts with a layer or two it does not cross whole.
            assert!(
                large <= 4 * (small + 10 * 40),
                "{small} visits, then {large}"
            );
        }
    }
}

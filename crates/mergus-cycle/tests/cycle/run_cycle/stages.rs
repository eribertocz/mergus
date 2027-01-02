//! Stages 1 to 4 read only project files, find every error at once and report cycles.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mergus_cycle::{ReadError, ReadPorts, read_laid_out, read_loads, read_project};
use mergus_ports::real::RealSqlParser;
use mergus_ports::{FileSystem, PortError, SeekRead};
use mergus_project::{Layout, ProjectError, ProjectWarning};
use mergus_sim::SimPython;

use crate::run_cycle::fixture::{COUNT, at, cleared, orders, plan, project, read, root};

/// A file system that records every path it is asked about.
#[cfg(test)]
struct Watched<'a> {
    inner: &'a dyn FileSystem,
    reads: Mutex<Vec<PathBuf>>,
    writes: Mutex<Vec<PathBuf>>,
}

#[cfg(test)]
impl Watched<'_> {
    fn read_at(&self, path: &Path) {
        self.reads.lock().unwrap().push(path.to_path_buf());
    }

    fn wrote_at(&self, path: &Path) {
        self.writes.lock().unwrap().push(path.to_path_buf());
    }
}

#[cfg(test)]
impl FileSystem for Watched<'_> {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.read_at(path);
        self.inner.read(path)
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        self.read_at(path);
        self.inner.open(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Write + Send>, PortError> {
        self.wrote_at(path);
        self.inner.create(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.wrote_at(path);
        self.inner.write(path, contents)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.wrote_at(path);
        self.inner.remove_file(path)
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.wrote_at(path);
        self.inner.remove_dir_all(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.wrote_at(from);
        self.inner.rename(from, to)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.wrote_at(path);
        self.inner.create_dir_all(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.read_at(path);
        self.inner.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.inner.exists(path)
    }
}

#[test]
fn mg_req_0701_stages_one_to_four_touch_no_data() {
    let files = orders(COUNT);
    files.create_dir_all(&at("work/candidates/f0")).unwrap();
    files
        .write(&at("work/candidates/f0/result.arrow"), b"rows")
        .unwrap();
    files.create_dir_all(&at("lake/data")).unwrap();
    files
        .write(&at("lake/data/orders.parquet"), b"rows")
        .unwrap();
    let watched = Watched {
        inner: &files,
        reads: Mutex::new(Vec::new()),
        writes: Mutex::new(Vec::new()),
    };
    let project = read(&watched);
    let planned = plan(&project, &BTreeSet::new(), 4);
    let _cleared = cleared();
    assert_eq!(planned.document().steps.len(), 3);
    assert!(watched.writes.lock().unwrap().is_empty());
    let reads = watched.reads.lock().unwrap();
    assert!(!reads.is_empty());
    for path in reads.iter() {
        let relative = path.strip_prefix(root()).unwrap();
        assert!(
            !relative.starts_with("work") && !relative.starts_with("lake"),
            "stages 1 to 4 read `{}`",
            relative.display()
        );
    }
}

#[cfg(test)]
fn errors_of(files: &dyn FileSystem) -> Vec<(String, Vec<ProjectError>)> {
    let parser = RealSqlParser::new();
    let ports = ReadPorts {
        files,
        parser: &parser,
        python: None,
        database: None,
    };
    match read_project(&ports, root()) {
        Err(ReadError::Invalid(groups)) => groups
            .into_iter()
            .map(|group| (group.path, group.errors))
            .collect(),
        other => panic!("expected errors, got {other:?}"),
    }
}

// size: one project with an error of each stage, told together
#[test]
fn mg_req_0702_all_errors_reported_together() {
    let files = project(&[
        (
            "code/project.toml",
            "name = \"sales\"\nfirst = 1\nsecond = 2\n",
        ),
        (
            "code/models/b_orders.model.yaml",
            "pauta: 1\nname: intermediate.b_orders\ncode: {duckdb: b_orders.sql}\n\
             columns: {id: int64}\n",
        ),
        ("code/models/b_orders.sql", "SELECT id FROM missing_one"),
        (
            "code/models/a_orders.model.yaml",
            "pauta: 1\nname: intermediate.a_orders\ncode: {duckdb: a_orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/a_orders.sql", "SELECT 1 AS id"),
        (
            "code/models/Bad-Name.model.yaml",
            "pauta: 1\nname: intermediate.bad/name\ncode: {duckdb: Bad-Name.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/Bad-Name.sql", "SELECT 1 AS id"),
        ("code/sources/erp.toml", "unknown = 1\n"),
    ]);
    // The layout is read before the configuration, but `code/project.toml` and `sources/` come
    // before `models/` in it.
    let groups = errors_of(&files);
    let paths: Vec<&str> = groups.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "code/project.toml",
            "code/sources/erp.toml",
            "code/models/Bad-Name.model.yaml"
        ]
    );
    let lines: Vec<Option<usize>> = groups[0].1.iter().map(ProjectError::line).collect();
    assert_eq!(lines, [Some(2), Some(3)]);

    let files = project(&[
        ("code/project.toml", "name = \"sales\"\n"),
        (
            "code/models/b_orders.model.yaml",
            "pauta: 1\nname: intermediate.b_orders\ncode: {duckdb: b_orders.sql}\n\
             columns: {id: int64}\n",
        ),
        ("code/models/b_orders.sql", "SELECT id FROM missing_one"),
        (
            "code/models/a_orders.model.yaml",
            "pauta: 1\nname: intermediate.a_orders\ncode: {duckdb: a_orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/a_orders.sql", "SELECT 1 AS id"),
        (
            "code/models/c_orders.model.yaml",
            "pauta: 1\nname: intermediate.c_orders\ncode: {duckdb: c_orders.sql}\n\
             columns: {id: int64}\n",
        ),
        (
            "code/models/c_orders.sql",
            "SELECT 1 AS id\nFROM missing_two\nJOIN missing_three ON true",
        ),
    ]);
    let groups = errors_of(&files);
    let paths: Vec<&str> = groups.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        paths,
        ["code/models/b_orders.sql", "code/models/c_orders.sql"]
    );
    let lines: Vec<Option<usize>> = groups[1].1.iter().map(ProjectError::line).collect();
    assert_eq!(lines, [Some(2), Some(3)]);
}

#[test]
fn mg_req_0702_identifier_errors_join_the_others() {
    // `ids.toml` gives both models one identifier, and one model reads a missing table. The collision
    // shows as the entry of `ids.toml` (MG-0311).
    let ids = "[model]\na_orders = \"mdl_sw4a23b2ujmhopsw\"\nb_orders = \"mdl_sw4a23b2ujmhopsw\"\n";
    let files = project(&[
        ("code/project.toml", "name = \"sales\"\n"),
        ("code/ids.toml", ids),
        (
            "code/models/a_orders.model.yaml",
            "pauta: 1\nname: intermediate.a_orders\ncode: {duckdb: a_orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/a_orders.sql", "SELECT 1 AS id"),
        (
            "code/models/b_orders.model.yaml",
            "pauta: 1\nname: intermediate.b_orders\ncode: {duckdb: b_orders.sql}\n\
             columns: {id: int64}\n",
        ),
        ("code/models/b_orders.sql", "SELECT id FROM missing_one"),
    ]);
    let codes: Vec<&str> = errors_of(&files)
        .iter()
        .flat_map(|(_, errors)| errors.iter().map(ProjectError::code))
        .collect();
    assert!(codes.contains(&"MG-0311"), "{codes:?}");
    assert!(codes.contains(&"MG-0661"), "{codes:?}");
}

#[test]
fn mg_req_0703_cycle_reported_in_order() {
    let files = project(&[
        ("code/project.toml", "name = \"sales\"\n"),
        (
            "code/models/a.model.yaml",
            "pauta: 1\nname: intermediate.a\ninputs: {c: intermediate.c}\ncode: {duckdb: a.sql}\n\
             columns: {id: int64}\n",
        ),
        ("code/models/a.sql", "SELECT * FROM c"),
        (
            "code/models/b.model.yaml",
            "pauta: 1\nname: intermediate.b\ninputs: {a: intermediate.a}\ncode: {duckdb: b.sql}\n\
             columns: {id: int64}\n",
        ),
        ("code/models/b.sql", "SELECT * FROM a"),
        (
            "code/models/c.model.yaml",
            "pauta: 1\nname: intermediate.c\ninputs: {b: intermediate.b}\ncode: {duckdb: c.sql}\n\
             columns: {id: int64}\n",
        ),
        ("code/models/c.sql", "SELECT * FROM b"),
    ]);
    let faults: Vec<(String, Option<usize>, String)> = errors_of(&files)
        .into_iter()
        .flat_map(|(path, errors)| {
            let errors = errors.into_iter();
            errors.map(move |error| (path.clone(), error.line(), error.rule().unwrap()))
        })
        .collect();
    let expected = ["a", "b", "c"].map(|name| {
        let path = format!("code/models/{name}.model.yaml");
        (path, Some(3), "T102".to_owned())
    });
    assert_eq!(faults, expected);
}

/// The text and the tree the real `Python` port gives of `code/models/b.py`, which reads `a`.
const B_PY: &str = "def b(a):\n    return a.lazy()\n";
const B_TREE: &str = r#"{"calls":[{"column":12,"keywords":[],"line":2,"name":"lazy","receiver":[{"kind":"name","name":"a"}]}],"functions":[{"async":false,"column":1,"line":1,"name":"b","parameters":[{"column":7,"kind":"positional","line":1,"name":"a"}],"returns":[{"column":5,"kind":"expression","line":2,"node":"Call"}]}],"imports":[],"version":1}"#;

#[test]
fn mg_req_0689_a_row_function_is_a_warning_of_the_project() {
    let text = B_PY.replace("lazy()", "map_rows(max)");
    let files = project(&[
        ("code/project.toml", "name = \"sales\"\n"),
        (
            "code/models/a.model.yaml",
            "pauta: 1\nname: intermediate.a\ncode: {duckdb: a.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/a.sql", "SELECT 1 AS id"),
        (
            "code/models/b.model.yaml",
            "pauta: 1\nname: intermediate.b\ninputs: {a: intermediate.a}\n\
             code: {python: {file: b.py, function: b}}\ncolumns: {id: int32}\n",
        ),
        ("code/models/b.py", &text),
    ]);
    let python = SimPython::new();
    python.record(text, B_TREE.replace("lazy", "map_rows"));
    let parser = RealSqlParser::new();
    let ports = ReadPorts {
        files: &files,
        parser: &parser,
        python: Some(&python),
        database: None,
    };
    let expected = ProjectWarning::RowFunction {
        path: "code/models/b.py".to_owned(),
        line: 2,
        column: 12,
        method: "map_rows".to_owned(),
    };
    assert_eq!(read_project(&ports, root()).unwrap().warnings, [expected]);
}

/// MG-REQ-1355.1: the layout that a caller read is not read again.
#[test]
fn mg_req_1355_1_a_layout_is_read_once() {
    let files = orders(COUNT);
    let parser = RealSqlParser::new();
    let ports = ReadPorts {
        files: &files,
        parser: &parser,
        python: None,
        database: None,
    };
    let whole = read_project(&ports, root()).unwrap();
    assert!(!whole.models.is_empty());
    let layout = Some(whole.layout.clone());
    assert_eq!(read_laid_out(&ports, root(), layout).unwrap(), whole);
    let none = read_laid_out(&ports, root(), Some(Layout::default())).unwrap();
    assert_eq!(none.models, []);
}

/// MG-REQ-0756.3: seeds with an error stop their own load alone, under no name.
#[test]
fn mg_req_0756_3_the_errors_of_the_seeds_are_theirs() {
    let of = |toml: &str| {
        let files = project(&[("code/project.toml", toml)]);
        let (read, broken) = read_loads(&files, root()).unwrap();
        assert_eq!(read.seeds.problems, []);
        broken.into_iter().collect::<Vec<_>>()
    };
    assert_eq!(of("name = \"sales\"\n"), []);
    let lost = "name = \"sales\"\n[seeds.shops]\ncolumns = { id = \"int\" }\n";
    let path = "code/project.toml".to_owned();
    let name = "shops".to_owned();
    let error = ProjectError::SeedWithoutFile {
        name,
        path,
        line: 2,
    };
    assert_eq!(of(lost), [(String::new(), vec![error])]);
}

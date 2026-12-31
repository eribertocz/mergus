//! MG-REQ-1355: which files a command reads once.

use std::path::{Path, PathBuf};

use mergus_ports::real::RealSqlParser;
use mergus_ports::{Environment, ParseOnce};
use mergus_sim::{SimEnvironment, SimFileSystem};

use super::{environment, on_a_project};
use crate::commands::ports::Ports;
use crate::commands::project::{ProjectEnvironment, is_project_file, of_command};

/// Only the texts of the project are read once: not its data, nor what Mergus writes.
#[test]
fn mg_req_1355_the_files_read_once() {
    let once = |path: &str| is_project_file(Path::new(path));
    for path in [
        "p/code/project.toml",
        "p/code/models/a.sql",
        "p/code/models/b.py",
        "p/code/models/a.model.yaml",
    ] {
        assert!(once(path), "{path}");
    }
    for path in [
        "p/data/a.csv",
        "p/code/ossie/sales.yaml",
        "p/toml",
        "p/mergus/published/a.sql",
        "p/mergus/x",
    ] {
        assert!(!once(path), "{path}");
    }
}

#[test]
fn mg_req_1355_a_command_reads_and_parses_with_what_it_is_given() {
    on_a_project(|machine, call, _| {
        let (files, real) = (SimFileSystem::new(), RealSqlParser::new());
        let parser = ParseOnce::new(&real);
        let ports = Ports::new(machine, call);
        let reading = ports.reading_with(&files, &parser);
        assert!(std::ptr::addr_eq(reading.files, &raw const files));
        assert!(std::ptr::addr_eq(reading.sql_parser, &raw const parser));
    });
}

/// MG-REQ-1551.7: a copy is read with the cache its own project sets.
#[test]
fn mg_req_1551_7_the_project_of_a_copy_is_in_the_copy() {
    let started = environment().with_args(["backup", "verify", "/copy"]);
    let found = of_command(&started, &SimFileSystem::new());
    assert_eq!(found, Some(PathBuf::from("/copy/project")));
}

/// MG-REQ-1354.2: the environment of `--project` differs in its current directory alone.
#[test]
fn mg_req_1354_2_the_variables_are_those_of_the_machine() {
    let inner = SimEnvironment::new([("HOME", "/home/ana"), ("PATH", "/bin")], None);
    let environment = ProjectEnvironment {
        inner: &inner,
        root: Some(PathBuf::from("/shop")),
    };
    assert_eq!(environment.names(), ["HOME", "PATH"]);
    assert_eq!(environment.var("PATH").as_deref(), Some("/bin"));
    assert_eq!(environment.current_dir().unwrap(), Path::new("/shop"));
}

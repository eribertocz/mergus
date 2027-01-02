//! A project in the simulated file system, read, planned and run without what a test does not
//! look at. The tests of `mergus-publish` use it too.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mergus_cycle::{Executed, ReadPorts, Run, read_project};
use mergus_plan::{Cleared, Gate, GateCheck, GateInput, Plan, evaluate};
use mergus_ports::FileSystem;
use mergus_ports::real::RealSqlParser;
use mergus_project::ReadProject;
use mergus_sim::SimFileSystem;

#[cfg(test)]
pub fn root() -> &'static Path {
    Path::new("/p")
}

/// The work folder of the project.
#[cfg(test)]
pub fn work() -> &'static Path {
    Path::new("/p/work")
}

/// `relative`, separated by `/`, under the root, one component at a time.
#[cfg(test)]
pub fn at(relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(root().to_path_buf(), |path, part| path.join(part))
}

/// A file system holding `files`, each relative to the root.
#[cfg(test)]
pub fn project(files: &[(&str, &str)]) -> SimFileSystem {
    let system = SimFileSystem::new();
    system.create_dir_all(root()).unwrap();
    for (path, text) in files {
        let path = at(path);
        system.create_dir_all(path.parent().unwrap()).unwrap();
        system.write(&path, text.as_bytes()).unwrap();
    }
    system
}

#[cfg(test)]
pub fn read(files: &dyn FileSystem) -> ReadProject {
    let parser = RealSqlParser::new();
    let ports = ReadPorts {
        files,
        parser: &parser,
        python: None,
        database: None,
    };
    read_project(&ports, root()).unwrap()
}

/// Stage 4 with every gate but credentials waiting for a later phase.
#[cfg(test)]
pub fn cleared() -> Cleared {
    let checks = Gate::ALL
        .into_iter()
        .filter(|gate| *gate != Gate::Credentials)
        .map(|gate| {
            let phase = "9.0".to_owned();
            (gate, GateCheck::NotApplicable { phase })
        })
        .collect();
    let input = GateInput {
        checks,
        required: Vec::new(),
        existence: BTreeMap::new(),
    };
    evaluate(&input).unwrap().clear().unwrap()
}

/// Finalizes `run`, whose outcome is not under test, and checks that the finalizer itself
/// did not fail.
#[cfg(test)]
pub fn end(run: Run<'_>) {
    let report = run.finish(Ok(Executed::Cancelled));
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
}

/// The fingerprint of `model` in `plan`.
#[cfg(test)]
pub fn fingerprint(plan: &Plan, model: &str) -> String {
    plan.document()
        .steps
        .iter()
        .find(|step| step.model == model)
        .unwrap()
        .fingerprint
        .clone()
}

//! Tests of models written in Pauta (MG-REQ-0600).

mod fields;
mod files;
mod made;
mod names;
mod prepared;
mod promised;
mod query;
mod round_trips;
mod schema;
mod together;
mod tool;
mod trial;

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{Declaration, Fault, read_declarations};
use mergus_sim::SimFileSystem;

/// The root of every project of these tests.
const ROOT: &str = "/project";

/// A file system with `files`, each a path relative to the project and its text.
#[cfg(test)]
fn project(files: &[(&str, &str)]) -> SimFileSystem {
    let system = SimFileSystem::new();
    for (path, text) in files {
        let path = Path::new(ROOT).join(path);
        let folder = path.parent().expect("a file is in a folder");
        system.create_dir_all(folder).expect("the folder is made");
        system
            .write(&path, text.as_bytes())
            .expect("the file is written");
    }
    system
}

/// The declarations of the project with `files`, and what is wrong in them.
#[cfg(test)]
fn declared(files: &[(&str, &str)]) -> (Vec<Declaration>, Vec<Fault>) {
    let folders = ["code/models", "code/sources"];
    read_declarations(&project(files), Path::new(ROOT), "code", &folders).expect("they are read")
}

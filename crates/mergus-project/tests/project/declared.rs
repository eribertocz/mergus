//! Projects of these tests, whose models are declarations with their code (MG-REQ-0600).

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{Layout, LayoutError, ProjectError, read_layout};
use mergus_sim::{SimFileSystem, WrittenModel};

/// The root of every project of these tests.
pub(crate) const ROOT: &str = "/project";

/// A file system with the files of `models` and `more`, each a path relative to the project and
/// its text.
#[cfg(test)]
pub(crate) fn project(models: &[WrittenModel], more: &[(&str, &str)]) -> SimFileSystem {
    let system = SimFileSystem::new();
    let own = models.iter().flat_map(WrittenModel::files);
    let more = more.iter();
    let more = more.map(|(path, text)| ((*path).to_owned(), (*text).to_owned()));
    for (path, text) in own.chain(more) {
        let path = Path::new(ROOT).join(path);
        let folder = path.parent().expect("a file is in a folder");
        system.create_dir_all(folder).expect("the folder is made");
        system
            .write(&path, text.as_bytes())
            .expect("the file is written");
    }
    system
}

/// The model `name` that reads nothing and gives the column `id`.
pub(crate) fn model(name: &str) -> WrittenModel {
    WrittenModel::sql(name, &[], &["id: int32"], "SELECT 1 AS id")
}

/// The layout of the project of `models` and `more`.
pub(crate) fn layout(
    models: &[WrittenModel],
    more: &[(&str, &str)],
) -> Result<Layout, LayoutError> {
    read_layout(&project(models, more), Path::new(ROOT))
}

/// The problems that `read` failed with.
#[cfg(test)]
pub(crate) fn problems<T>(read: Result<T, LayoutError>) -> Vec<ProjectError> {
    match read {
        Err(LayoutError::Invalid(problems)) => problems,
        Err(other) => panic!("{other}"),
        Ok(_) => panic!("the project has no problem"),
    }
}

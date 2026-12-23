//! A Polars model, the directory its child works in, and what is copied there (MG-REQ-0679.1,
//! MG-REQ-0679.4).

use std::path::{Component, Path, PathBuf};

use mergus_ports::{EntryKind, FileSystem, SqlValue};

use crate::PolarsError;

/// The copy of the model file in the child's directory.
const MODEL: &str = "model.py";

/// The copy of the project's `lib` in the child's directory.
const LIB: &str = "lib";

/// The directory of compiled modules that Python leaves beside its files.
const COMPILED: &str = "__pycache__";

/// A `.py` model whose steps Polars runs, in one child (MG-REQ-0679).
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// The model, as errors name it.
    pub name: String,
    /// The model's Python file, as an absolute path.
    pub module: PathBuf,
    /// The project's `lib` directory, as an absolute path; it comes first on `sys.path`. It may
    /// not exist.
    pub lib: PathBuf,
    /// The steps the model's result reads, directly or through other steps, each after the
    /// steps it reads; the last one is the result.
    pub steps: Vec<Step>,
}

/// A step: a function of the model's file.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// The function's name.
    pub name: String,
    /// Its parameters, in order.
    pub parameters: Vec<Parameter>,
}

/// One parameter of a [`Step`], passed as a keyword argument.
#[derive(Clone, Debug, PartialEq)]
pub struct Parameter {
    /// The parameter's name.
    pub name: String,
    /// What it reads.
    pub source: Source,
}

/// What a [`Parameter`] reads.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// Another step of the same file, earlier in [`Model::steps`].
    Step(String),
    /// An input of the model, by its name, such as another model of the project.
    Input(String),
    /// A parameter of the project or of the run, by its value: the function receives a `str`,
    /// an `int`, a `float`, a `bool`, a `datetime.date`, a `datetime.datetime`, in UTC for an
    /// instant, or a `list` of one of them (MG-REQ-0695).
    Value(SqlValue),
}

/// Returns the working directory of `model` in the run whose work directory is `work_dir`:
/// `<work_dir>/polars/<model>`.
///
/// # Errors
///
/// Fails with [`PolarsError::InvalidName`] when the model is not exactly one plain path
/// component: empty, `.`, `..`, absolute, with a separator or a Windows prefix.
pub fn model_dir(work_dir: &Path, model: &str) -> Result<PathBuf, PolarsError> {
    let mut components = Path::new(model).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(part)), None) if part == model => {
            Ok(work_dir.join("polars").join(model))
        }
        _ => Err(PolarsError::InvalidName {
            name: model.to_owned(),
        }),
    }
}

/// Creates the directory `dir` with the copies of the files of `model`, after removing what an
/// earlier child left there (MG-REQ-0679.4).
pub(crate) fn prepare(
    files: &dyn FileSystem,
    dir: &Path,
    model: &Model,
) -> Result<(), PolarsError> {
    if files.exists(dir)? {
        files.remove_dir_all(dir)?;
    }
    files.create_dir_all(dir)?;
    files.write(&dir.join(MODEL), &files.read(&model.module)?)?;
    let copy = dir.join(LIB);
    files.create_dir_all(&copy)?;
    if files.exists(&model.lib)? {
        let root = files.canonicalize(&model.lib)?;
        copy_dir(files, &root, &root, &copy)?;
    }
    Ok(())
}

/// Copies the files under `from`, a directory inside `root`, to the existing directory `to`. A
/// link is followed only to a file inside `root`: the child reads nothing else of the machine
/// (MG-REQ-0688.2), so a module behind any other link is missing for it.
fn copy_dir(
    files: &dyn FileSystem,
    root: &Path,
    from: &Path,
    to: &Path,
) -> Result<(), PolarsError> {
    for path in files.list_dir(from)? {
        let Some(name) = path.file_name() else {
            continue;
        };
        let copy = to.join(name);
        match files.entry(&path)?.kind {
            EntryKind::Directory if name != COMPILED => {
                files.create_dir_all(&copy)?;
                copy_dir(files, root, &path, &copy)?;
            }
            EntryKind::File => files.write(&copy, &files.read(&path)?)?,
            EntryKind::SymbolicLink => {
                // A link to nothing is no file.
                let Ok(target) = files.canonicalize(&path) else {
                    continue;
                };
                if target.starts_with(root) && files.entry(&target)?.kind == EntryKind::File {
                    files.write(&copy, &files.read(&target)?)?;
                }
            }
            EntryKind::Directory | EntryKind::Other => {}
        }
    }
    Ok(())
}

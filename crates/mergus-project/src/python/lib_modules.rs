//! Shared code lives in `lib` (MG-REQ-0618): its modules, read without importing them, and
//! the fingerprint inputs of the models that import them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_contracts::hash::sha256_hex;
use mergus_ports::{FileSystem, Python, PythonImport};

use super::{imports, parse, row_functions};
use crate::{LayoutError, ProjectError, ProjectWarning, PythonModelError};

/// The folder of the shared modules.
const LIB: &str = "code/lib";

/// The prefix of the fingerprint input of a `lib` module (MG-REQ-0618.2).
const INPUT_PREFIX: &str = "lib:";

/// One `code/lib/<module>.py`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PythonLibModule {
    /// The path of the file, relative to the project root.
    pub path: String,
    /// `sha256:<hex>`, the SHA-256 of the bytes of the file (MG-REQ-0618.2).
    pub hash: String,
    /// The other `lib` modules it imports directly, by name (MG-REQ-0618.1).
    pub imports: BTreeSet<String>,
    /// The Python functions it applies to rows (MG-REQ-0689).
    pub warnings: Vec<ProjectWarning>,
}

/// The modules of `lib/`, by module name: the stem of the file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PythonLib {
    /// Every module, by name.
    pub modules: BTreeMap<String, PythonLibModule>,
}

impl PythonLib {
    /// Returns the fingerprint inputs of a file with `imports`: `lib:<module>` to the hash of
    /// each `lib` module it imports, directly or through other `lib` modules
    /// (MG-REQ-0618.2).
    #[must_use]
    pub fn fingerprint_inputs(&self, imports: &[PythonImport]) -> BTreeMap<String, String> {
        let mut inputs = BTreeMap::new();
        let mut pending: Vec<String> = self.imported(imports).into_iter().collect();
        while let Some(name) = pending.pop() {
            let Some(module) = self.modules.get(&name) else {
                continue;
            };
            if inputs
                .insert(format!("{INPUT_PREFIX}{name}"), module.hash.clone())
                .is_none()
            {
                pending.extend(module.imports.iter().cloned());
            }
        }
        inputs
    }

    /// The warnings of the modules of `inputs`, the fingerprint inputs of a file
    /// (MG-REQ-0689).
    pub(super) fn warnings(&self, inputs: &BTreeMap<String, String>) -> Vec<ProjectWarning> {
        inputs
            .keys()
            .filter_map(|input| self.modules.get(input.strip_prefix(INPUT_PREFIX)?))
            .flat_map(|module| module.warnings.iter().cloned())
            .collect()
    }

    /// Adds to `problems` every import of the file at `path` that is not allowed
    /// (MG-REQ-0687.2).
    pub(super) fn check_imports(
        &self,
        path: &str,
        imports: &[PythonImport],
        problems: &mut Vec<PythonModelError>,
    ) {
        let is_lib = |name: &str| self.modules.contains_key(name);
        imports::check(path, imports, &is_lib, problems);
    }

    /// The `lib` modules `imports` import directly: each absolute import whose first name
    /// part is a module of `lib` (MG-REQ-0618.1).
    fn imported(&self, imports: &[PythonImport]) -> BTreeSet<String> {
        imports
            .iter()
            .filter(|import| import.level == 0)
            .filter_map(|import| import.module.as_deref())
            .filter_map(|module| module.split('.').next())
            .filter(|first| self.modules.contains_key(*first))
            .map(str::to_owned)
            .collect()
    }
}

/// A module of `lib/`: its name, what is kept of it and what it imports.
type Imported = (String, PythonLibModule, Vec<PythonImport>);

/// Reads every `code/lib/*.py` of the project at `root` through `python`, which parses each
/// without importing it (MG-REQ-0618.1). A project without `lib/` has no module.
///
/// # Errors
///
/// Fails with [`LayoutError::Invalid`] carrying the syntax error of every module that is not
/// valid Python (MG-REQ-0611.1), in the port's order, or else every import that is not allowed
/// (MG-REQ-0687.2), and with [`LayoutError::Port`] when a
/// file cannot be read or `python` fails otherwise.
pub fn read_python_lib(
    files: &dyn FileSystem,
    root: &Path,
    python: &dyn Python,
) -> Result<PythonLib, LayoutError> {
    let folder = root.join(LIB);
    if !files.exists(&folder)? {
        return Ok(PythonLib::default());
    }
    let mut trees = Vec::new();
    let mut problems = Vec::new();
    for entry in files.list_dir(&folder)? {
        let Some(name) = module_name(files, &entry) else {
            continue;
        };
        let bytes = files.read(&entry)?;
        let path = format!("{LIB}/{name}.py");
        let tree = match parse(&path, &bytes, python) {
            Ok(tree) => tree,
            Err(LayoutError::Invalid(found)) => {
                problems.extend(found);
                continue;
            }
            Err(error) => return Err(error),
        };
        let module = PythonLibModule {
            warnings: row_functions::warnings(&path, &tree),
            path,
            hash: format!("sha256:{}", sha256_hex(&bytes)),
            imports: BTreeSet::new(),
        };
        trees.push((name.to_owned(), module, tree.imports));
    }
    if !problems.is_empty() {
        return Err(LayoutError::Invalid(problems));
    }
    with_imports(&trees)
}

/// The modules of `trees`, each with the modules of `lib/` it imports.
///
/// # Errors
///
/// Fails with [`LayoutError::Invalid`] carrying every import that is not allowed
/// (MG-REQ-0687.2).
fn with_imports(trees: &[Imported]) -> Result<PythonLib, LayoutError> {
    let mut lib = PythonLib {
        modules: trees
            .iter()
            .map(|(name, module, _)| (name.clone(), module.clone()))
            .collect(),
    };
    let mut foreign = Vec::new();
    for (name, module, imports) in trees {
        lib.check_imports(&module.path, imports, &mut foreign);
        let imported = lib.imported(imports);
        if let Some(module) = lib.modules.get_mut(name) {
            module.imports = imported;
        }
    }
    if !foreign.is_empty() {
        let foreign = foreign.into_iter().map(ProjectError::Python).collect();
        return Err(LayoutError::Invalid(foreign));
    }
    Ok(lib)
}

/// The module name of `entry` of `lib/`: the stem of a `.py` file; `None` for anything else.
fn module_name<'a>(files: &dyn FileSystem, entry: &'a Path) -> Option<&'a str> {
    let is_py = entry.extension().is_some_and(|found| found == "py");
    if !is_py || files.list_dir(entry).is_ok() {
        return None;
    }
    entry.file_stem().and_then(|stem| stem.to_str())
}

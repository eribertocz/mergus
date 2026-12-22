//! Python functions applied to rows are named (MG-REQ-0689).

use std::collections::BTreeMap;

use mergus_ports::{PythonCall, PythonSegment, PythonTree};

use super::to_usize;
use crate::ProjectWarning;

/// The Polars methods that run a Python function on rows or batches (MG-REQ-0689).
const ROW_METHODS: [&str; 5] = [
    "map_elements",
    "map_batches",
    "map_rows",
    "map_groups",
    "apply",
];

/// The package whose names the methods are.
const POLARS: &str = "polars";

/// The warning of every call of `tree`, anywhere in the file at `path`, that runs a Python
/// function on rows or batches, in the order of its calls (MG-REQ-0689). A function of
/// another module, such as `helpers.apply(...)`, is no Polars method.
pub(super) fn warnings(path: &str, tree: &PythonTree) -> Vec<ProjectWarning> {
    let names = Names::of(tree);
    tree.calls
        .iter()
        .filter_map(|call| {
            let method = names.method(call)?;
            Some(ProjectWarning::RowFunction {
                path: path.to_owned(),
                line: to_usize(call.line),
                column: to_usize(call.column),
                method: method.to_owned(),
            })
        })
        .collect()
}

/// The names the imports of a file define.
struct Names<'a> {
    /// The module each name of `import <module>` holds.
    modules: BTreeMap<&'a str, &'a str>,
    /// The function each name of `from polars import <function>` holds.
    functions: BTreeMap<&'a str, &'a str>,
}

impl<'a> Names<'a> {
    fn of(tree: &'a PythonTree) -> Self {
        let mut modules = BTreeMap::new();
        let mut functions = BTreeMap::new();
        for import in tree.imports.iter().filter(|import| import.level == 0) {
            let Some(module) = import.module.as_deref() else {
                continue;
            };
            let first = module.split('.').next().unwrap_or(module);
            match (import.name.as_deref(), import.alias.as_deref()) {
                (None, alias) => {
                    modules.insert(alias.unwrap_or(first), first);
                }
                (Some(name), alias) if first == POLARS => {
                    functions.insert(alias.unwrap_or(name), name);
                }
                _ => {}
            }
        }
        Self { modules, functions }
    }

    /// The method of [`ROW_METHODS`] that `call` calls, if any.
    fn method(&self, call: &'a PythonCall) -> Option<&'a str> {
        let name = call.name.as_deref()?;
        let method = match call.receiver.as_slice() {
            [] => self.functions.get(name).copied()?,
            [PythonSegment::Name { name: root }] => match self.modules.get(root.as_str()) {
                Some(module) if *module != POLARS => return None,
                _ => name,
            },
            _ => name,
        };
        ROW_METHODS.contains(&method).then_some(method)
    }
}

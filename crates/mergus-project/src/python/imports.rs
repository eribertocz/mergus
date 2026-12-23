//! What a `.py` model and a `lib` module may import (MG-REQ-0687.2).

use mergus_ports::PythonImport;

use super::stdlib::STDLIB;
use super::to_usize;
use crate::PythonModelError;

/// The only installed package a model imports.
const POLARS: &str = "polars";

/// Adds to `problems` every import of the file at `path` whose module is not `polars`, a
/// module of the standard library of the pinned Python or a module of `lib/`, which `is_lib`
/// tells. A relative import has none of them: a model and a `lib` module are in no package.
/// Each statement gives one problem per module, however many names it takes from it.
pub(super) fn check(
    path: &str,
    imports: &[PythonImport],
    is_lib: &dyn Fn(&str) -> bool,
    problems: &mut Vec<PythonModelError>,
) {
    let mut last = None;
    for import in imports {
        if import.level == 0 && allowed(import, is_lib) {
            continue;
        }
        let module = written(import);
        let place = (import.line, import.column, module.clone());
        let instead = meant(import).filter(|module| is_lib(module));
        if last.as_ref() == Some(&place) {
            // Another name of the same statement can be the one of `lib/`.
            if let Some(PythonModelError::ForeignImport { instead: known, .. }) =
                problems.last_mut()
            {
                *known = known.take().or_else(|| instead.map(str::to_owned));
            }
            continue;
        }
        last = Some(place);
        problems.push(PythonModelError::ForeignImport {
            path: path.to_owned(),
            line: to_usize(import.line),
            column: to_usize(import.column),
            module,
            instead: instead.map(str::to_owned),
        });
    }
}

/// Whether the first name part of the module of `import` is allowed.
fn allowed(import: &PythonImport, is_lib: &dyn Fn(&str) -> bool) -> bool {
    let module = import.module.as_deref().unwrap_or_default();
    let first = module.split('.').next().unwrap_or_default();
    first == POLARS || STDLIB.binary_search(&first).is_ok() || is_lib(first)
}

/// The module of `lib/` that `import` would mean if `lib/` were a package: `x` in
/// `import lib.x`, `from lib import x`, `from . import x` and `from .x import y`.
fn meant(import: &PythonImport) -> Option<&str> {
    let module = import.module.as_deref().unwrap_or_default();
    let within = if import.level > 0 {
        module
    } else {
        module.strip_prefix("lib")?
    };
    let first = within.trim_start_matches('.').split('.').next();
    first
        .filter(|name| !name.is_empty())
        .or(import.name.as_deref())
}

/// The module of `import` as its statement writes it: `a.b`, `.shared`, `.`.
fn written(import: &PythonImport) -> String {
    let dots = ".".repeat(to_usize(import.level));
    format!("{dots}{}", import.module.as_deref().unwrap_or_default())
}

//! The top-level modules of the standard library of the pinned Python (MG-REQ-0681.3):
//! `sys.stdlib_module_names` of Python 3.13.

/// The names, one on each line, in the order of their bytes.
const NAMES: &str = include_str!("stdlib.txt");

/// Whether `module` is one of them.
pub(crate) fn is_standard(module: &str) -> bool {
    NAMES.lines().any(|name| name == module)
}

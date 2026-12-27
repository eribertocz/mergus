//! The failures of the local file system, each with its operation and path (MG-REQ-0153.4).

use std::io;
use std::path::Path;

use crate::{Operation, Place, PortError, PortName};

/// Returns the path as text for an error message.
pub(super) fn shown(path: &Path) -> String {
    path.display().to_string()
}

/// The place of `operation` on `path`.
pub(super) fn place(operation: Operation, path: &Path) -> Place {
    Place::new(PortName::FileSystem, operation, shown(path))
}

/// Gives the port error of an I/O error of `operation` on `path`.
pub(super) fn at(operation: Operation, path: &Path) -> impl Fn(io::Error) -> PortError {
    move |error| place(operation, path).io(&error)
}

//! The failures of the local file system, each with its operation and path (MG-REQ-0153.4).

use std::io;
use std::path::Path;
use std::thread;
use std::time::Duration;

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

/// How many times Windows is asked again, and the pause between two times: half a second in all.
const TURNS: u32 = 50;
const PAUSE: Duration = Duration::from_millis(10);

/// What `operation` gives. Windows refuses for a moment a file that another process replaces, or
/// that a scanner reads: there it is asked again, and a refusal that lasts is the answer.
pub(super) fn settled<T>(operation: impl Fn() -> io::Result<T>) -> io::Result<T> {
    let mut result = operation();
    for _ in 0..TURNS {
        if !result.as_ref().is_err_and(passes) {
            break;
        }
        thread::sleep(PAUSE);
        result = operation();
    }
    result
}

/// Whether `error` is one that Windows gives for a moment: access denied while a file is replaced
/// (5), and used or locked by another process (32 and 33).
fn passes(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

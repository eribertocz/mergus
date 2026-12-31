//! MG-REQ-1323: errors are reported grouped by file.

use mergus_contracts::{Diagnostic, Location, Text};

use crate::commands::diagnostic::group;

/// Errors of several files, interleaved, come out grouped by file in order of first
/// appearance; errors without a file come last.
#[test]
fn mg_req_1323_interleaved_errors_are_grouped() {
    let of = |file: Option<&str>, message: &str| Diagnostic {
        rule: None,
        code: "MG-0304",
        warning: false,
        message: Text::verbatim(message),
        location: file.map(|file| Location {
            file: file.to_owned(),
            line: Some(1),
            column: None,
        }),
        hint: None,
        next: Vec::new(),
        source: None,
    };
    let grouped = group(vec![
        of(Some("b.toml"), "1"),
        of(None, "2"),
        of(Some("a.toml"), "3"),
        of(Some("b.toml"), "4"),
        of(Some("a.toml"), "5"),
    ]);
    let order: Vec<String> = grouped.iter().map(|d| d.message.to_string()).collect();
    assert_eq!(order, ["1", "4", "3", "5", "2"]);
}

//! MG-REQ-1346: where each line of an error comes from.

use crate::layout::render;
use std::path::Path;

use mergus_contracts::{Diagnostic, Language, Location, Text};
use mergus_ports::FileSystem as _;
use mergus_ports::real::RealFileSystem;
use mergus_runtime::Resolved;

fn diagnostic(code: &'static str, location: Option<Location>, source: Option<&str>) -> Diagnostic {
    Diagnostic {
        rule: None,
        code,
        warning: false,
        message: Text::verbatim("key `nmae` is not allowed"),
        location,
        hint: None,
        next: Vec::new(),
        source: source.map(str::to_owned),
    }
}

fn at(file: &str, line: Option<usize>, column: Option<usize>) -> Option<Location> {
    Some(Location {
        file: file.to_owned(),
        line,
        column,
    })
}

/// The cause the catalog gives `code`.
pub(super) fn why(code: &'static str) -> String {
    Resolved::of(&diagnostic(code, None, None))
        .unwrap()
        .why(Language::English)
}

/// The code of every catalog file, but those of a retired code.
fn codes() -> Vec<&'static str> {
    let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/errors");
    let mut codes = Vec::new();
    let files = RealFileSystem.list_dir(Path::new(directory)).unwrap();
    let files = files.iter();
    for path in files.filter(|path| path.extension().is_some_and(|it| it == "md")) {
        let text = String::from_utf8(RealFileSystem.read(path).unwrap()).unwrap();
        if !text.contains("\n- Status: retired\n") {
            let code = path.file_stem().unwrap().to_str().unwrap().to_owned();
            codes.push(&*code.leak());
        }
    }
    assert!(codes.len() > 200, "{codes:?}");
    codes
}

fn text(diagnostic: &Diagnostic) -> String {
    render(&Resolved::of(diagnostic).unwrap(), Language::English, false)
}

#[test]
fn mg_req_1346_error_lines_sources() {
    error_lines_sources_1();
    error_lines_sources_2();
    error_lines_sources_3();
    error_lines_sources_4();
    error_lines_sources_5();
}

/// MG-REQ-1346.1: the title is the message, `-->` the location, the excerpt only with a line.
fn error_lines_sources_1() {
    let with_line = text(&diagnostic(
        "MG-0304",
        at("code/project.toml", Some(12), Some(3)),
        Some("a.nmae = 1"),
    ));
    let lines: Vec<&str> = with_line.lines().collect();
    assert_eq!(lines[0], "error[MG-0304]: key `nmae` is not allowed");
    assert_eq!(lines[1], "  --> code/project.toml:12:3");
    assert_eq!(lines[2], "   |");
    assert_eq!(lines[3], "12 | a.nmae = 1");
    let line_only = text(&diagnostic(
        "MG-0304",
        at("code/project.toml", Some(2), None),
        Some("x"),
    ));
    assert!(
        line_only.contains("  --> code/project.toml:2\n"),
        "{line_only}"
    );
    let no_line = text(&diagnostic(
        "MG-0302",
        at("code/models/Orders.sql", None, None),
        None,
    ));
    assert!(
        no_line.contains("  --> code/models/Orders.sql\n"),
        "{no_line}"
    );
    assert!(
        !no_line.contains(" |"),
        "no excerpt without a line: {no_line}"
    );
    let nowhere = text(&diagnostic("MG-1302", None, None));
    assert!(
        !nowhere.contains("-->") && !nowhere.contains(" |"),
        "{nowhere}"
    );
    assert!(nowhere.starts_with("error[MG-1302]: key `nmae` is not allowed\n"));
}

/// MG-REQ-1346.2: one `^` at the column, or under the first character without one.
fn error_lines_sources_2() {
    let source = Some("a.nmae = 1");
    let column = text(&diagnostic(
        "MG-0304",
        at("code/project.toml", Some(2), Some(3)),
        source,
    ));
    assert!(column.contains("\n 2 | a.nmae = 1\n   |   ^\n"), "{column}");
    let first = text(&diagnostic(
        "MG-0304",
        at("code/project.toml", Some(2), None),
        source,
    ));
    assert!(first.contains("\n 2 | a.nmae = 1\n   | ^\n"), "{first}");
    let tab = text(&diagnostic(
        "MG-0304",
        at("code/project.toml", Some(2), Some(3)),
        Some("\tx = 1"),
    ));
    assert!(tab.contains("\n   | \t ^\n"), "a tab stays a tab: {tab:?}");
    assert_eq!(column.matches('^').count(), 1);
}

/// MG-REQ-1346.3: `why` is the first paragraph of `## Cause` of the catalog file.
fn error_lines_sources_3() {
    let why = "A loaded table is `raw.<table>`, with the name that it has in its connection. Two \
               connections of the project load a table of the same name, capitals aside, so both \
               would write in one table.";
    assert_eq!(super::layout::why("MG-0317"), why);
    let shown = text(&diagnostic(
        "MG-0317",
        at("code/models/b/a.sql", None, None),
        None,
    ));
    assert!(shown.contains(&format!("\n   = why: {why}\n")), "{shown}");
    for code in codes() {
        let cause = super::layout::why(code);
        assert!(!cause.is_empty() && !cause.contains('\n'), "{code}");
    }
}

/// MG-REQ-1346.4: `fix` is the diagnostic's hint.
fn error_lines_sources_4() {
    let mut precise = diagnostic("MG-1301", None, None);
    precise.hint = Some(Text::verbatim("Use `validate`."));
    assert!(text(&precise).contains("\n   = fix: Use `validate`.\n"));
    let unexplained = diagnostic("MG-1302", None, None);
    let catalog_hint = Resolved::of(&unexplained).unwrap().hint(Language::English);
    let generic = text(&diagnostic("MG-1302", None, None));
    assert!(
        generic.contains(&format!("\n   = fix: {catalog_hint}\n")),
        "{generic}"
    );
}

/// MG-REQ-1346.5: `more` is always `mergus explain <code>`.
fn error_lines_sources_5() {
    for code in codes() {
        for location in [None, at("code/project.toml", Some(1), None)] {
            let shown = text(&diagnostic(code, location, Some("x = 1")));
            let last = shown.trim_end().lines().last().unwrap();
            assert_eq!(last, format!("   = more: mergus explain {code}"));
        }
    }
}

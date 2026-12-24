//! The `crate-size` check: no crate holds more code than one owner can keep in mind
//! (MG-REQ-0117).
//!
//! It counts the lines of the Rust files under the `src/` of each member, `xtask` included,
//! without:
//!
//! - blank lines and lines that hold only a comment;
//! - the files under a directory named `tests`;
//! - the modules under `#[cfg(test)]`, written in place or in files of their own. A module
//!   under any other condition, such as `#[cfg(all(test, unix))]`, counts.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::content::lexer::{self, Kind, Token};
use crate::failure::Failure;
use crate::workspace;

/// The most lines of code a crate may hold (MG-REQ-0117).
const MAX_CRATE_LINES: usize = 10_000;

/// The attribute of a test module, as tokens.
const CFG_TEST: [&str; 7] = ["#", "[", "cfg", "(", "test", ")", "]"];

/// Checks the size of every member of the workspace in `root`.
///
/// # Errors
///
/// Fails with one line per crate over the limit, or if a directory or file cannot be read.
pub(crate) fn check(root: &Path) -> Result<(), Failure> {
    Failure::from_problems("crate-size", &problems(root, MAX_CRATE_LINES)?)
}

/// Lists the members in `root` that hold more than `limit` lines of code.
///
/// # Errors
///
/// Fails if a directory or file cannot be read.
fn problems(root: &Path, limit: usize) -> Result<Vec<String>, Failure> {
    let mut problems = Vec::new();
    for member in workspace::members(root)? {
        let count = crate_lines(&member.dir.join("src"))?;
        if count > limit {
            problems.push(format!(
                "MG-REQ-0117: `{}` has {count} lines of code under `src/`, more than {limit}",
                member.name
            ));
        }
    }
    Ok(problems)
}

/// Counts the lines of code under `src`, the source directory of a crate, or 0 when it does
/// not exist.
///
/// # Errors
///
/// Fails if a directory or file cannot be read.
fn crate_lines(src: &Path) -> Result<usize, Failure> {
    if !src.is_dir() {
        return Ok(0);
    }
    let mut counts = Vec::new();
    let mut test_modules = Vec::new();
    for path in workspace::rust_files(src)? {
        let file = Source::read(&workspace::read(&path)?);
        let modules = module_dir(&path);
        test_modules.extend(file.test_modules.iter().map(|name| modules.join(name)));
        counts.push((path, file.lines));
    }
    let counted = |path: &Path| {
        let inside = path.strip_prefix(src).unwrap_or(path);
        let in_tests = inside
            .parent()
            .is_some_and(|dir| dir.components().any(|part| part.as_os_str() == "tests"));
        // The module `x` is `x.rs` or `x/mod.rs`, and its own modules are under `x/`.
        let in_test_module = test_modules
            .iter()
            .any(|module| path.starts_with(module) || path == module.with_extension("rs"));
        !in_tests && !in_test_module
    };
    Ok(counts
        .iter()
        .filter(|(path, _)| counted(path))
        .map(|(_, lines)| lines)
        .sum())
}

/// The directory that holds the modules a file declares: its own for a crate root or a
/// `mod.rs`, and the one named after it for any other file.
fn module_dir(path: &Path) -> PathBuf {
    let root = ["lib.rs", "main.rs", "mod.rs"]
        .iter()
        .any(|name| path.file_name().is_some_and(|file| file == *name));
    if root {
        path.parent().map(Path::to_path_buf).unwrap_or_default()
    } else {
        path.with_extension("")
    }
}

/// What one Rust file adds to the size of its crate.
#[derive(Debug, PartialEq, Eq)]
struct Source {
    /// Its lines of code outside the test modules it holds.
    lines: usize,
    /// The test modules it declares in files of their own.
    test_modules: Vec<String>,
}

impl Source {
    /// Reads the text of a Rust file.
    fn read(text: &str) -> Self {
        let tokens = lexer::tokens(text);
        let mut code: BTreeSet<usize> = lexer::code_lines(text);
        let mut test_modules = Vec::new();
        let mut starts = 0..tokens.len();
        while let Some(at) = starts.next() {
            let Some((first, module)) = tokens.get(at).zip(TestModule::at(&tokens, at)) else {
                continue;
            };
            let last = tokens
                .get(module.end)
                .map_or(usize::MAX, |token| token.line);
            code.retain(|line| !(first.line..=last).contains(line));
            test_modules.extend(module.file);
            // The end is a `;` or a `}`: no module starts there.
            starts = module.end..tokens.len();
        }
        Self {
            lines: code.len(),
            test_modules,
        }
    }
}

/// A module under `#[cfg(test)]`.
struct TestModule {
    /// The index of its last token: the `;` or the closing brace.
    end: usize,
    /// Its name, when it is in a file of its own.
    file: Option<String>,
}

impl TestModule {
    /// Reads the test module whose first attribute starts at the token `start`, if one does.
    fn at(tokens: &[Token], start: usize) -> Option<Self> {
        let mut at = start;
        let mut tested = false;
        while is_punct(tokens, at, '#') && is_punct(tokens, at + 1, '[') {
            tested |= is_cfg_test(tokens.get(at..)?);
            at = closing(tokens, at + 1)? + 1;
        }
        if !tested {
            return None;
        }
        if is_word(tokens, at, "pub") {
            at += 1;
            if is_punct(tokens, at, '(') {
                at = closing(tokens, at)? + 1;
            }
        }
        if !is_word(tokens, at, "mod") {
            return None;
        }
        let Kind::Word(name) = &tokens.get(at + 1)?.kind else {
            return None;
        };
        let body = at + 2;
        if is_punct(tokens, body, ';') {
            return Some(Self {
                end: body,
                file: Some(name.clone()),
            });
        }
        Some(Self {
            end: closing(tokens, body)?,
            file: None,
        })
    }
}

/// Whether `tokens` start with `#[cfg(test)]`.
fn is_cfg_test(tokens: &[Token]) -> bool {
    tokens.len() >= CFG_TEST.len()
        && tokens
            .iter()
            .zip(CFG_TEST)
            .all(|(token, wanted)| match &token.kind {
                Kind::Word(word) => word == wanted,
                Kind::Punct(punct) => wanted.chars().eq([*punct]),
                Kind::Str(_) => false,
            })
}

/// The index of the token that closes the bracket at `open`, or `None` when `open` is not a
/// bracket or nothing closes it.
fn closing(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0_usize;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            Kind::Punct('(' | '[' | '{') => depth += 1,
            Kind::Punct(')' | ']' | '}') => depth = depth.checked_sub(1)?,
            _ => {}
        }
        if depth == 0 {
            return (index > open).then_some(index);
        }
    }
    None
}

fn is_punct(tokens: &[Token], at: usize, wanted: char) -> bool {
    tokens
        .get(at)
        .is_some_and(|token| token.kind == Kind::Punct(wanted))
}

fn is_word(tokens: &[Token], at: usize, wanted: &str) -> bool {
    tokens
        .get(at)
        .is_some_and(|token| matches!(&token.kind, Kind::Word(word) if word == wanted))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::{MAX_CRATE_LINES, Source, check, problems};
    use crate::workspace;
    use crate::workspace::tests::scratch;

    /// Writes the files of a workspace into an empty directory unique to `name`.
    fn workspace_of(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
        let root = scratch(name);
        for (path, text) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        root
    }

    fn lines(text: &str) -> usize {
        Source::read(text).lines
    }

    #[test]
    fn mg_req_0117_a_crate_over_the_limit_fails_with_its_count() {
        let root = workspace_of(
            "crate-size-limit",
            &[
                ("crates/mergus-a/Cargo.toml", ""),
                ("crates/mergus-a/src/lib.rs", "mod b;\nconst A: u8 = 1;\n"),
                ("crates/mergus-a/src/b.rs", "\n// c\nconst B: u8 = 2;\n"),
                ("crates/mergus-a/tests/a.rs", "const T: u8 = 3;\n"),
                ("crates/mergus-b/Cargo.toml", ""),
            ],
        );
        assert_eq!(
            problems(&root, 2).unwrap(),
            ["MG-REQ-0117: `mergus-a` has 3 lines of code under `src/`, more than 2"]
        );
        assert_eq!(problems(&root, 3).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn mg_req_0117_the_limit_is_10_000_lines_and_fails_the_check() {
        assert_eq!(MAX_CRATE_LINES, 10_000);
        let at_limit = "const A: u8 = 1;\n".repeat(10_000);
        let root = workspace_of(
            "crate-size-check",
            &[
                ("crates/mergus-a/Cargo.toml", ""),
                ("crates/mergus-a/src/lib.rs", &at_limit),
            ],
        );
        assert!(check(&root).is_ok());
        let file = root.join("crates/mergus-a/src/lib.rs");
        fs::write(file, format!("{at_limit}const B: u8 = 1;\n")).unwrap();
        let failure = check(&root).unwrap_err();
        assert_eq!(
            format!("{failure:?}"),
            "check `crate-size` failed:\n  MG-REQ-0117: `mergus-a` has 10001 lines of code \
             under `src/`, more than 10000"
        );
    }

    #[test]
    fn mg_req_0117_test_files_do_not_count() {
        let code = "const A: u8 = 1;\n";
        let root = workspace_of(
            "crate-size-tests",
            &[
                ("crates/mergus-a/Cargo.toml", ""),
                (
                    "crates/mergus-a/src/lib.rs",
                    "mod a;\n#[cfg(test)]\nmod checks;\n#[cfg(test)]\nmod nested;\n",
                ),
                ("crates/mergus-a/src/checks.rs", code),
                ("crates/mergus-a/src/checks/inner.rs", code),
                ("crates/mergus-a/src/nested/mod.rs", code),
                ("crates/mergus-a/src/a.rs", "#[cfg(test)]\nmod cases;\n"),
                ("crates/mergus-a/src/a/cases.rs", code),
                ("crates/mergus-a/src/a/tests/more.rs", code),
                // Neither is a test module: the first two only share its name.
                ("crates/mergus-a/src/cases.rs", &code.repeat(2)),
                ("crates/mergus-a/src/a/checks.rs", code),
                ("crates/mergus-a/src/tests.rs", code),
            ],
        );
        assert_eq!(
            problems(&root, 0).unwrap(),
            ["MG-REQ-0117: `mergus-a` has 5 lines of code under `src/`, more than 0"]
        );
    }

    #[test]
    fn mg_req_0117_test_modules_in_place_do_not_count() {
        assert_eq!(
            lines("a();\n#[cfg(test)]\nmod tests {\n    fn b() { c(\"}\"); }\n}\nd();\n"),
            2
        );
        assert_eq!(
            lines("#[deny(x)]\n#[cfg(test)]\n#[doc = \"]\"]\npub(crate) mod t {\n}\na();\n"),
            1
        );
        assert_eq!(lines("#![deny(x)]\n#[cfg(test)]\nmod t {\n}\na();\n"), 2);
        assert_eq!(lines("#[cfg(test)]\npub mod t {}\na();\n"), 1);
        // Without a body it is no module: its lines count.
        assert_eq!(lines("#[cfg(test)]\nmod t a\n"), 2);
    }

    #[test]
    fn mg_req_0117_only_modules_under_cfg_test_are_left_out() {
        for text in [
            "#[cfg(test)]\nfn a() {}\nmod b {}\n",
            "#[cfg(unix)]\nmod a {\n}\n",
            "#[cfg(all(test, unix))]\nmod a {\n}\n",
            "#[cfg(test)]\nuse a;\nmod b;\n",
        ] {
            let read = Source::read(text);
            assert_eq!(read.lines, 3, "{text}");
            assert!(read.test_modules.is_empty(), "{text}");
        }
        assert_eq!(
            Source::read("mod a;\n#[cfg(test)]\nmod b;\n#[cfg(test)]\npub(super) mod c;\n"),
            Source {
                lines: 1,
                test_modules: vec!["b".to_owned(), "c".to_owned()],
            }
        );
    }

    #[test]
    fn mg_req_0117_a_workspace_without_sources_passes() {
        assert!(check(Path::new("no-such-workspace")).is_ok());
    }

    #[test]
    fn mg_req_0117_this_repository_passes_and_ci_runs_the_check() {
        check(&workspace::root().unwrap()).unwrap();
        assert!(crate::ci::STEPS.contains(&"crate-size"));
        assert!(crate::USAGE.contains("|crate-size|"));
        let justfile = workspace::read(&workspace::root().unwrap().join("justfile")).unwrap();
        assert!(justfile.contains("\ncrate-size:\n    cargo xtask crate-size\n"));
    }
}

//! MG-REQ-0106: every public function and trait of the command API of `mergus-runtime`, of
//! `mergus-adapter` and of `mergus-contracts` has an example that runs as a doctest.
//!
//! This check finds the entry points without one; `cargo test --doc` runs the examples. An
//! example marked `ignore`, `no_run` or `compile_fail` does not run, so it does not count.
//! The sources are read as `rustfmt` lays them out.

use std::path::Path;

use crate::failure::Failure;
use crate::workspace;

/// The directories whose public functions and traits need an example, from the root of the
/// repository.
const DOCUMENTED: [&str; 3] = [
    "crates/mergus-adapter/src",
    "crates/mergus-contracts/src",
    "crates/mergus-runtime/src",
];

/// The commands behind the command API, no entry points: `mergus-cli` still reaches them, so
/// they are public until its last command moves (#810).
const COMMANDS: &str = "crates/mergus-runtime/src/commands/";

/// How a public function or trait starts.
const STARTS: [&str; 4] = ["pub fn ", "pub const fn ", "pub async fn ", "pub trait "];

/// The words after a fence that mark an example Rust runs, beside `edition<year>`.
const RUNS: [&str; 2] = ["rust", "should_panic"];

/// The `doctests` check.
///
/// # Errors
///
/// Fails with one line per function or trait without an example, or if a file cannot be read.
pub(crate) fn check(root: &Path) -> Result<(), Failure> {
    Failure::from_problems("doctests", &problems(root)?)
}

/// Lists every public function and trait under `root` without an example that runs.
///
/// # Errors
///
/// Fails if a file cannot be read.
fn problems(root: &Path) -> Result<Vec<String>, Failure> {
    let mut problems = Vec::new();
    for directory in DOCUMENTED {
        for path in workspace::rust_files(&root.join(directory))? {
            let shown = workspace::show(root, &path);
            if shown.starts_with(COMMANDS) {
                continue;
            }
            for (line, name) in without_example(&workspace::read(&path)?) {
                problems.push(format!(
                    "MG-REQ-0106: {shown}: line {line}: `{name}` has no example that runs"
                ));
            }
        }
    }
    Ok(problems)
}

/// The public functions and traits of `source` without an example that runs, each with its
/// line, starting at 1. The unit tests at the end of a file are not read.
fn without_example(source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut documentation = Vec::new();
    for (line, number) in source.lines().zip(1..) {
        let text = line.trim_start();
        if text == "#[cfg(test)]" {
            break;
        }
        if let Some(comment) = text.strip_prefix("///") {
            documentation.push(comment.trim());
            continue;
        }
        if let Some(item) = STARTS.iter().find_map(|start| text.strip_prefix(start))
            && !has_example(&documentation)
        {
            let end = |character: char| !character.is_alphanumeric() && character != '_';
            let name = item.split(end).next().unwrap_or_default();
            // `$function` is the pattern of a macro: the functions it declares are named, and
            // documented, where it is called.
            if !name.is_empty() {
                found.push((number, name.to_owned()));
            }
        }
        // An attribute, on one line or more, is between the documentation and its item.
        if text.is_empty() || line.ends_with([';', '{', '}']) {
            documentation.clear();
        }
    }
    found
}

/// Whether `documentation`, the lines of a comment, has an example that runs.
fn has_example(documentation: &[&str]) -> bool {
    let mut inside = false;
    for line in documentation {
        let Some(words) = line.strip_prefix("```") else {
            continue;
        };
        inside = !inside;
        let mut words = words
            .split(',')
            .map(str::trim)
            .filter(|word| !word.is_empty());
        if inside && words.all(|word| RUNS.contains(&word) || word.starts_with("edition")) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{check, problems, without_example};
    use crate::workspace;

    /// The names of the items of `source` without an example that runs.
    fn names(source: &str) -> Vec<String> {
        without_example(source)
            .into_iter()
            .map(|(_, name)| name)
            .collect()
    }

    #[test]
    fn mg_req_0106_every_entry_point_has_an_example() {
        let root = workspace::root().unwrap();
        assert_eq!(problems(&root).unwrap(), Vec::<String>::new());
        assert!(check(&root).is_ok());
    }

    #[test]
    fn mg_req_0106_an_entry_point_without_an_example_fails() {
        let source = "/// Runs.\npub fn run<T>() {\n}\n\n    /// Reads.\n    pub const fn read(self) {}\n\n\
                      /// Hears.\npub trait Listener<T>: Send {\n}\n\nfn private() {\n}\n\n\
                      pub(crate) fn inner() {\n}\n\npub struct Call {\n}\n";
        assert_eq!(
            without_example(source),
            [
                (2, "run".to_owned()),
                (6, "read".to_owned()),
                (9, "Listener".to_owned())
            ]
        );
    }

    #[test]
    fn mg_req_0106_only_an_example_that_runs_counts() {
        let item = |fence: &str| {
            format!("/// Runs.\n///\n/// ```{fence}\n/// run();\n/// ```\npub fn run() {{\n}}\n")
        };
        for fence in ["", "rust", "should_panic", "rust,edition2024"] {
            assert_eq!(names(&item(fence)), Vec::<String>::new(), "{fence}");
        }
        for fence in ["ignore", "no_run", "rust,no_run", "compile_fail", "text"] {
            assert_eq!(names(&item(fence)), ["run"], "{fence}");
        }
    }

    #[test]
    fn mg_req_0106_an_example_belongs_to_its_own_item() {
        let example = "/// ```\n/// run();\n/// ```\n";
        // An attribute of several lines does not separate an item from its documentation.
        let attribute = "#[expect(\n    clippy::unused,\n    reason = \"none\"\n)]\n";
        let source = format!("{example}{attribute}pub fn run() {{\n}}\npub fn stop() {{\n}}\n");
        assert_eq!(names(&source), ["stop"]);
        let constant = format!("{example}pub const ONE: u8 = 1;\npub fn run() {{\n}}\n");
        assert_eq!(names(&constant), ["run"]);
        let declared = "macro_rules! commands {\n    (pub fn $function:ident) => {\n        pub fn \
                        $function() {}\n    };\n}\ncommands! {\n    pub fn run;\n}\n";
        assert_eq!(names(declared), ["run"]);
        let tests = "#[cfg(test)]\nmod tests {\n    pub fn helper() {\n    }\n}\n";
        assert_eq!(names(tests), Vec::<String>::new());
    }
}

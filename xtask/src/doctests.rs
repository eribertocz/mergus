//! MG-REQ-0106: every public function and trait of the command API of `mergus-runtime`, of
//! `mergus-adapter` and of `mergus-contracts` has an example that runs as a doctest.
//!
//! This check finds the entry points without one; `cargo test --doc` runs the examples. An
//! example marked `ignore`, `no_run` or `compile_fail` does not run, so it does not count.
//! The sources are read as `rustfmt` lays them out.

use crate::content::{Check, File, Finding};

/// The name of the check.
const NAME: &str = "doctests";

/// The check (MG-REQ-0106).
pub(crate) const DOCTESTS: Check = Check {
    name: NAME,
    findings,
};

/// The directories whose public functions and traits need an example, from the root of the
/// repository.
const DOCUMENTED: [&str; 3] = [
    "crates/mergus-adapter/src/",
    "crates/mergus-contracts/src/",
    "crates/mergus-runtime/src/",
];

/// How a public function or trait starts.
const STARTS: [&str; 4] = ["pub fn ", "pub const fn ", "pub async fn ", "pub trait "];

/// The words after a fence that mark an example Rust runs, beside `edition<year>`.
const RUNS: [&str; 2] = ["rust", "should_panic"];

/// Reports each public function and trait of a documented directory without an example that
/// runs.
fn findings(file: &File) -> Vec<Finding> {
    let documented = DOCUMENTED.iter().any(|at| file.path.starts_with(at));
    let text = file.text.as_deref().filter(|_| documented);
    let found = without_example(text.unwrap_or_default()).into_iter();
    found
        .map(|(line, name)| {
            let message = format!("`{name}` has no example that runs (MG-REQ-0106)");
            file.finding(line, NAME, message)
        })
        .collect()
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
    let fences = documentation
        .iter()
        .filter_map(|line| line.strip_prefix("```"));
    // Every second fence closes an example.
    fences.step_by(2).any(|words| {
        let mut words = words.split(',').map(str::trim);
        words.all(|word| word.is_empty() || RUNS.contains(&word) || word.starts_with("edition"))
    })
}

#[cfg(test)]
mod tests {
    use super::{DOCTESTS, findings, without_example};
    use crate::content::{self, File};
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
        content::check(&root, DOCTESTS).unwrap();
    }

    #[test]
    fn mg_req_0106_only_the_command_api_and_the_contracts_need_examples() {
        let shown = |path: &str| -> Vec<String> {
            let file = File {
                path: path.to_owned(),
                text: Some("\npub fn run() {\n}\n".to_owned()),
            };
            findings(&file).iter().map(ToString::to_string).collect()
        };
        let path = "crates/mergus-runtime/src/lib.rs";
        assert_eq!(
            shown(path),
            [format!(
                "{path}:2: doctests: `run` has no example that runs (MG-REQ-0106)"
            )]
        );
        assert_eq!(
            shown("crates/mergus-cycle/src/lib.rs"),
            Vec::<String>::new()
        );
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
        let attribute = "#[deprecated(\n    since = \"1\",\n    note = \"none\"\n)]\n";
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

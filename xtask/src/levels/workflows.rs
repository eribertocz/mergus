//! Whether GitHub can read a workflow as YAML: it marks a file it cannot read as failed and
//! never runs it (MG-REQ-0107).
//!
//! `xtask` has no YAML library, so this finds what its own reader of the subset the workflows
//! use refuses, and the values without quotes that a full reader refuses.

use crate::release_trigger::yaml;

/// What makes the workflow `name`, whose text is `text`, no valid YAML.
pub(crate) fn problems(name: &str, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if let Err(error) = yaml::parse(text) {
        problems.push(format!("{name} is not YAML: {error}"));
    }
    let mut block = None;
    for (index, line) in text.lines().enumerate() {
        let indent = line.len() - line.trim_start().len();
        if line.trim().is_empty() || block.is_some_and(|block| indent > block) {
            continue;
        }
        block = None;
        let entry = line.trim_start().trim_start_matches("- ");
        let Some((_, value)) = entry.split_once(": ").filter(|_| !entry.starts_with('#')) else {
            continue;
        };
        let value = value.trim_start();
        if value.starts_with(['|', '>']) {
            // The other keys of an entry of a list are as deep as its first key.
            block = Some(line.len() - entry.len());
        } else if breaks_yaml(value) {
            let number = index + 1;
            problems.push(format!(
                "{name}:{number} is not YAML: quote the value `{value}`"
            ));
        }
    }
    problems
}

/// Whether a value without quotes starts with a character YAML reserves, or holds a `:` that
/// YAML reads as the end of a key: the last character, or one before a space.
fn breaks_yaml(value: &str) -> bool {
    let plain = value.split(" #").next().unwrap_or_default().trim_end();
    if plain.starts_with(['"', '\'', '[', '{', '#']) {
        return false;
    }
    plain.starts_with(['@', '`', '%']) || plain.ends_with(':') || plain.contains(": ")
}

#[cfg(test)]
mod tests {
    use super::problems;

    /// A workflow with one step that runs `run`.
    fn workflow(run: &str) -> String {
        format!(
            "name: x\njobs:\n  a:\n    steps:\n      - name: \"b: c\" # d: e\n        run: {run}\n"
        )
    }

    #[test]
    fn mg_req_0107_a_value_that_breaks_yaml_is_found() {
        for run in [
            "cargo test --package mergus-sim --test sim -- differential::",
            "cargo test -- containers:: # the database",
            "echo a: b",
            "@echo",
        ] {
            let found = problems("nightly.yml", &workflow(run));
            assert!(
                found
                    .iter()
                    .any(|line| line.starts_with("nightly.yml:6 is not YAML")),
                "{run}: {found:?}"
            );
        }
        let found = problems("nightly.yml", "name: x\n\tjobs: y\n");
        assert!(
            found[0].starts_with("nightly.yml is not YAML: line 2"),
            "{found:?}"
        );
    }

    #[test]
    fn mg_req_0107_the_key_after_a_block_is_read() {
        let step = "steps:\n  - run: |\n      a: b: c\n    name: d: e, longer than the block\n";
        let found = problems("ci.yml", step);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("ci.yml:4 is not YAML"), "{found:?}");
    }

    #[test]
    fn mg_req_0107_quotes_and_blocks_hold_any_text() {
        for run in [
            "cargo test -- containers::a",
            "\"cargo test -- containers::\"",
            "|\n          cargo test -- containers::\n\n          echo a: b:",
        ] {
            assert_eq!(problems("ci.yml", &workflow(run)), Vec::<String>::new());
        }
    }
}

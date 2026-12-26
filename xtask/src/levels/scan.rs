//! Reads Rust sources as `rustfmt` lays them out: the public parsing functions of the crates,
//! and the tests of a file.

use std::collections::BTreeSet;
use std::path::Path;

use crate::failure::Failure;
use crate::workspace;

/// The attribute that ignores a test, written in two parts so that the `scope` guard, which
/// reads the text of the lines, does not take this file for one that ignores a test.
pub(super) const IGNORE: &str = concat!("#", "[ignore");

/// The crates whose public functions no user reaches: the simulator and the reader of this
/// repository are test tools.
const NOT_PRODUCT: [&str; 3] = ["mergus-repo", "mergus-sim", "xtask"];

/// The public parsing functions of the product, `<crate>::[<Type>::]<function>`.
///
/// A public function parses or serializes when it is named `parse`, `parse_*`, `from_json`,
/// `to_json`, `*_to_json` or `canonical_*`, or when it is named `read` or `read_*` and takes
/// the document itself. One that takes a port is not listed: it reads files whose text a
/// listed function parses, or has DuckDB or Python parse SQL or Python for it. One that takes
/// an attached source is not listed either: it extracts rows.
///
/// # Errors
///
/// Fails if a file cannot be read.
pub(crate) fn parsing_functions(root: &Path) -> Result<BTreeSet<String>, Failure> {
    let mut found = BTreeSet::new();
    for member in workspace::members(root)? {
        let src = member.dir.join("src");
        if NOT_PRODUCT.contains(&member.name.as_str()) || !src.is_dir() {
            continue;
        }
        let krate = member.name.replace('-', "_");
        for path in workspace::rust_files(&src)? {
            // The generated types of the contracts are read by `mergus_contracts::read`.
            if workspace::show(&src, &path).starts_with("generated/") {
                continue;
            }
            for (name, signature) in public_functions(&workspace::read(&path)?) {
                if parses(&name, &signature) {
                    found.insert(format!("{krate}::{name}"));
                }
            }
        }
    }
    Ok(found)
}

/// Whether the public function `name`, with the text `signature`, parses or serializes.
fn parses(name: &str, signature: &str) -> bool {
    let function = name.rsplit("::").next().unwrap_or(name);
    if ["dyn ", "Ports", "AttachedSource"]
        .iter()
        .any(|port| signature.contains(port))
    {
        return false;
    }
    match function {
        "parse" | "from_json" | "to_json" | "read" => true,
        other => {
            other.starts_with("parse_")
                || other.starts_with("read_")
                || other.starts_with("canonical_")
                || other.ends_with("_to_json")
        }
    }
}

/// The public functions of `source`, each `[<Type>::]<function>`, with their signatures.
pub(crate) fn public_functions(source: &str) -> Vec<(String, String)> {
    let mut owner = None;
    let mut found = Vec::new();
    let mut lines = source.lines().peekable();
    while let Some(line) = lines.next() {
        if line == "mod tests {" {
            break;
        }
        if line == "}" {
            owner = None;
        }
        if line.starts_with("impl") {
            owner = Some(implemented(line));
        }
        let text = line.trim_start();
        let function = ["pub fn ", "pub const fn "]
            .iter()
            .find_map(|start| text.strip_prefix(start));
        let Some(function) = function else {
            continue;
        };
        let name = function.split(['(', '<']).next().unwrap_or_default();
        let mut signature = text.to_owned();
        while !signature.ends_with('{') && !signature.ends_with(';') {
            let Some(next) = lines.next() else { break };
            signature.push(' ');
            signature.push_str(next.trim());
        }
        let name = match &owner {
            Some(owner) => format!("{owner}::{name}"),
            None => name.to_owned(),
        };
        found.push((name, signature));
    }
    found
}

/// The type an `impl` line implements, without its generics.
fn implemented(line: &str) -> String {
    let line = line.split(" for ").last().unwrap_or(line);
    let line = line.trim_start_matches("impl");
    let line = match line.strip_prefix('<') {
        Some(generics) => generics.split_once("> ").map_or("", |(_, rest)| rest),
        None => line,
    };
    let end = |character: char| !character.is_alphanumeric() && character != '_';
    let line = line.trim();
    line.split(end).next().unwrap_or_default().to_owned()
}

/// Whether the crate of `function`, `<crate>::[<Type>::]<function>`, has such a function.
///
/// # Errors
///
/// Fails if a file cannot be read.
pub(crate) fn exists(root: &Path, function: &str) -> Result<bool, Failure> {
    let Some((krate, name)) = function.split_once("::") else {
        return Ok(false);
    };
    let src = root
        .join("crates")
        .join(krate.replace('_', "-"))
        .join("src");
    if !src.is_dir() {
        return Ok(false);
    }
    for path in workspace::rust_files(&src)? {
        let functions = public_functions(&workspace::read(&path)?);
        if functions.iter().any(|(found, _)| found == name) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether a file under `src` has `code` outside a comment.
///
/// # Errors
///
/// Fails if a file cannot be read.
pub(crate) fn code_has(src: &Path, code: &str) -> Result<bool, Failure> {
    for path in workspace::rust_files(src)? {
        let text = workspace::read(&path)?;
        let mut lines = text
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"));
        if lines.any(|line| line.contains(code)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The text of the test `name` of `source`, from its name to its last line; `None` when
/// `source` has no such `#[test]` or it is ignored.
pub(crate) fn test(source: &str, name: &str) -> Option<String> {
    let lines: Vec<&str> = source.lines().collect();
    let start = lines.iter().position(|line| {
        let line = line.trim_start();
        line.strip_prefix("fn ")
            .and_then(|rest| rest.strip_prefix(name))
            .is_some_and(|rest| rest.starts_with('('))
    })?;
    let attributes: Vec<&str> = lines[..start]
        .iter()
        .rev()
        .map(|line| line.trim_start())
        .take_while(|line| line.starts_with('#') || line.starts_with("//"))
        .collect();
    let ignored = attributes.iter().any(|line| line.starts_with(IGNORE));
    if ignored || !attributes.contains(&"#[test]") {
        return None;
    }
    let indent = lines[start].len() - lines[start].trim_start().len();
    let end = format!("{}}}", " ".repeat(indent));
    let length = lines[start..].iter().position(|line| *line == end)?;
    Some(lines[start..=start + length].join("\n"))
}

/// Whether the test `name` of `source` is inside a `proptest!` block.
pub(crate) fn in_proptest(source: &str, name: &str) -> bool {
    let mut inside = false;
    for line in source.lines() {
        match line {
            "proptest! {" => inside = true,
            "}" => inside = false,
            line if inside && line.trim_start().starts_with(&format!("fn {name}(")) => return true,
            _ => {}
        }
    }
    false
}

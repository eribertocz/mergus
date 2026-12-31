//! What a Python file asks to have installed, in its `script` block (PEP 723), and the names of
//! the files it brings (`T115`).

use mergus_contracts::{Text, text};

use super::declaration::Code;
use crate::python::STDLIB;

/// The line that begins the block.
const OPENS: &str = "# /// script";

/// The line that ends it.
const CLOSES: &str = "# ///";

/// What is wrong with the Python files of `code`: two of one name, one that hides a module of
/// Python, and a `script` block that cannot be understood or that is not in the main file.
pub(super) fn problems(code: &Code) -> Vec<Text> {
    let mut found = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for file in std::iter::once(&code.file).chain(&code.includes) {
        let name = file.stem().to_lowercase();
        if names.contains(&name) {
            found.push(text!("project-pauta-python-twice", name = file.stem()));
        }
        names.push(name);
    }
    for file in &code.includes {
        if opens(&file.text) {
            found.push(text!(
                "project-pauta-script-in-include",
                file = &file.written
            ));
        }
        if STDLIB.contains(&file.stem()) {
            let name = file.stem();
            found.push(text!(
                "project-pauta-hides-python",
                file = &file.written,
                name
            ));
        }
    }
    if let Err(why) = script(&code.file.text) {
        found.push(text!(
            "project-pauta-script",
            file = &code.file.written,
            why
        ));
    }
    found
}

/// Whether a line of `text` begins a `script` block.
fn opens(text: &str) -> bool {
    text.lines().any(|line| line == OPENS)
}

/// Reads the `script` block of `text`, when it has one.
fn script(text: &str) -> Result<(), Text> {
    let mut lines = text.lines().skip_while(|line| *line != OPENS);
    if lines.next().is_none() {
        return Ok(());
    }
    let rest: Vec<&str> = lines.collect();
    let held = rest
        .iter()
        .take_while(|line| **line == "#" || line.starts_with("# "));
    let held: Vec<&str> = held.copied().collect();
    let end = held.iter().rposition(|line| *line == CLOSES);
    let Some(end) = end else {
        return Err(text!("project-pauta-script-open"));
    };
    if rest.iter().skip(end).any(|line| *line == OPENS) || held[..end].contains(&OPENS) {
        return Err(text!("project-pauta-script-twice"));
    }
    let lines = held[..end].iter();
    let toml: Vec<&str> = lines
        .map(|line| line.strip_prefix("# ").unwrap_or(""))
        .collect();
    let table: toml::Table = toml
        .join("\n")
        .parse()
        .map_err(|error: toml::de::Error| Text::verbatim(error.message()))?;
    if let Some(python) = table.get("requires-python") {
        let range = python.as_str().filter(|range| is_specifiers(range));
        range.ok_or_else(|| text!("project-pauta-script-python"))?;
    }
    let Some(packages) = table.get("dependencies") else {
        return Ok(());
    };
    let packages = packages
        .as_array()
        .ok_or_else(|| text!("project-pauta-script-list"))?;
    for package in packages {
        let shown = package.as_str().unwrap_or_default();
        if !is_requirement(shown) {
            return Err(text!("project-pauta-script-package", package = shown));
        }
    }
    Ok(())
}

/// Whether `text` is a requirement of PEP 508: a name, its extras, a range of versions or an
/// address, and the condition after `;`.
fn is_requirement(text: &str) -> bool {
    let text = text.trim();
    let name = text
        .find(|character: char| !(character.is_ascii_alphanumeric() || "._-".contains(character)))
        .unwrap_or(text.len());
    let (name, rest) = text.split_at(name);
    let edges = |byte: Option<char>| byte.is_some_and(|byte| byte.is_ascii_alphanumeric());
    if !edges(name.chars().next()) || !edges(name.chars().next_back()) {
        return false;
    }
    let mut rest = rest.trim_start();
    if let Some(extras) = rest.strip_prefix('[') {
        let Some((extras, after)) = extras.split_once(']') else {
            return false;
        };
        let good = |extra: &str| {
            let extra = extra.trim();
            edges(extra.chars().next())
                && extra
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        };
        if !extras.trim().is_empty() && !extras.split(',').all(good) {
            return false;
        }
        rest = after.trim_start();
    }
    if let Some(address) = rest.strip_prefix('@') {
        return !address.trim().is_empty();
    }
    let (versions, condition) = match rest.split_once(';') {
        Some((versions, condition)) => (versions.trim(), Some(condition)),
        None => (rest.trim_end(), None),
    };
    let inside = versions
        .strip_prefix('(')
        .and_then(|all| all.strip_suffix(')'));
    is_specifiers(inside.unwrap_or(versions))
        && condition.is_none_or(|condition| !condition.trim().is_empty())
}

/// Whether `text` is a range of versions of PEP 440, such as `>=3.11,<4`, or empty.
fn is_specifiers(text: &str) -> bool {
    let is_specifier = |part: &str| {
        let part = part.trim();
        let version = ["===", "~=", "==", "!=", "<=", ">=", "<", ">"]
            .iter()
            .find_map(|operator| part.strip_prefix(operator));
        let Some(version) = version.map(str::trim) else {
            return false;
        };
        let version = version.strip_prefix(['v', 'V']).unwrap_or(version);
        version.starts_with(|first: char| first.is_ascii_digit())
            && version
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-+!*".contains(c))
    };
    let text = text.trim().trim_end_matches(',');
    text.is_empty() || text.split(',').all(is_specifier)
}

#[cfg(test)]
mod tests {
    use super::{is_requirement, is_specifiers, script};

    #[test]
    fn mg_req_0600_4_the_script_block_is_read() {
        let block = |inside: &str| format!("import x\n# /// script\n{inside}# ///\n# more\n");
        assert_eq!(script("def model(): pass\n"), Ok(()));
        let good = "# requires-python = \">=3.11\"\n#\n# dependencies = [\n#   \"a==1\",\n# ]\n";
        assert_eq!(script(&block(good)), Ok(()));
        assert!(script(&block("# requires-python = 3\n")).is_err());
        assert!(script(&block("# dependencies = [\"==1\"]\n")).is_err());
        assert!(script(&block("# dependencies = [1]\n")).is_err());
        assert!(script(&block("x = 1\n")).is_err());
        assert!(script(&[block(""), block("")].concat()).is_err());
        assert!(script(&block("# /// script\n")).is_err());
        assert_eq!(script(&block("# requires-python = \">=3.11\"\n")), Ok(()));
    }

    #[test]
    fn mg_req_0600_4_a_package_is_a_requirement() {
        for good in [
            "numpy",
            "scikit-learn==1.5.2",
            "a[x,y] >=1, <2 ; python_version < '3.12'",
            "a (>=1)",
            "a @ https://example.com/a.whl",
            "a[]~=1.0",
            "a[x-y]",
        ] {
            assert!(is_requirement(good), "{good}");
        }
        for bad in [
            "", "-a", "a-", "a b", "a[x", "a[-]", "a[x!]", "a==", "a @", "a>=1;", "a=1",
        ] {
            assert!(!is_requirement(bad), "{bad}");
        }
        assert!(is_specifiers(""));
        assert!(is_specifiers("==3.*"));
        assert!(!is_specifiers("3.11"));
    }
}

//! `release-notices` and `release-licenses`: the licenses the files of a release name
//! (MG-REQ-1631).
//!
//! `cargo xtask release-notices --target <triple> --output <file>` writes the `NOTICES` of
//! the archive of one target: the repository's `NOTICE`, then one entry for each third-party
//! crate linked into the binary. The crates are those of the locked graph that `cargo tree`
//! shows for the target, without build dependencies and procedural macros, whose code runs
//! only while compiling.
//!
//! `cargo xtask release-licenses <sbom>...` fails when a component of a CycloneDX SBOM does
//! not carry its license as an SPDX expression or identifier.

mod licenses;
mod sbom;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use crate::cargo;
use crate::failure::Failure;
use crate::json::Json;
use crate::workspace;

pub(crate) use sbom::check as check_sboms;

/// The crate whose binary the archives hold.
const BINARY_CRATE: &str = "mergus-cli";

/// The line that opens the entry of a crate.
const RULE: &str =
    "================================================================================";

/// The line between two license texts of a crate.
const TEXT_RULE: &str =
    "--------------------------------------------------------------------------------";

/// A crate as `cargo metadata` describes it.
struct Crate {
    /// Its SPDX license expression.
    license: String,
    /// The authors its manifest names.
    authors: Vec<String>,
    /// The directory of its sources.
    dir: PathBuf,
}

/// Runs `cargo xtask release-notices`.
///
/// # Errors
///
/// Fails on wrong arguments, when Cargo fails, when a linked crate names no license or a
/// license whose text is not known, or when a file cannot be read or written.
pub(crate) fn run(args: &[String]) -> Result<(), Failure> {
    let [target_flag, target, ui_flag, ui, output_flag, output] = args else {
        return Err(usage());
    };
    if target_flag != "--target" || ui_flag != "--ui" || output_flag != "--output" {
        return Err(usage());
    }
    let ui = libraries(&Json::parse(&workspace::read(Path::new(ui))?)?)?;
    let root = workspace::root()?;
    let linked = linked(&cargo::output(&root, &tree_arguments(target))?)?;
    let metadata = ["metadata", "--format-version", "1", "--locked"];
    let crates = crates(&Json::parse(&cargo::output(&root, &metadata)?)?);
    let own = workspace::read(&root.join("NOTICE"))?;
    let apache = workspace::read(&root.join("LICENSE"))?;
    let text = notices(&own, &linked, &crates, &apache)? + &ui;
    let output = Path::new(output);
    fs::write(output, text).map_err(|error| Failure::io(output, &error))
}

fn usage() -> Failure {
    Failure::new(
        "usage: cargo xtask release-notices --target <triple> --ui <libraries.json> \
         --output <file>",
    )
}

/// The arguments of `cargo tree` that list what is linked into the binary for `target`.
fn tree_arguments(target: &str) -> [&str; 11] {
    [
        "tree",
        "--locked",
        "--package",
        BINARY_CRATE,
        "--edges",
        "normal,no-proc-macro",
        "--target",
        target,
        "--prefix",
        "none",
        "--format={p}",
    ]
}

/// Reads the third-party crates of the output of `cargo tree`, by name and version. A crate
/// of this repository is shown with its path, and a third-party one without it, because
/// crates.io is the only source allowed (MG-REQ-1746.3).
///
/// # Errors
///
/// Fails on a line that names no crate and version, or when there is no third-party crate.
fn linked(tree: &str) -> Result<BTreeSet<(String, String)>, Failure> {
    let mut found = BTreeSet::new();
    for line in tree.lines().filter(|line| !line.is_empty()) {
        let line = line.strip_suffix(" (*)").unwrap_or(line);
        if line.ends_with(')') {
            continue;
        }
        match line.split_once(" v") {
            Some((name, version))
                if version.starts_with(|first: char| first.is_ascii_digit())
                    && !version.contains(' ') =>
            {
                found.insert((name.to_owned(), version.to_owned()));
            }
            _ => {
                return Err(Failure::new(format!("`cargo tree` shows no crate: {line}")));
            }
        }
    }
    if found.is_empty() {
        return Err(Failure::new("`cargo tree` shows no third-party crate"));
    }
    Ok(found)
}

/// Reads the packages of `cargo metadata`, by name and version.
fn crates(metadata: &Json) -> BTreeMap<(String, String), Crate> {
    let packages = metadata.get("packages").map_or(&[][..], Json::items);
    packages.iter().filter_map(package).collect()
}

fn package(package: &Json) -> Option<((String, String), Crate)> {
    let text = |key: &str| package.get(key).and_then(Json::as_str);
    let key = (text("name")?.to_owned(), text("version")?.to_owned());
    let authors = package.get("authors").map_or(&[][..], Json::items);
    let found = Crate {
        license: licenses::spdx(text("license").unwrap_or_default()),
        authors: authors
            .iter()
            .filter_map(|author| author.as_str().map(str::to_owned))
            .collect(),
        dir: Path::new(text("manifest_path")?).parent()?.to_owned(),
    };
    Some((key, found))
}

/// Writes `NOTICES`: `own`, the repository's `NOTICE`, then the entry of each linked crate,
/// sorted by name and version. `apache` is the text of the Apache License 2.0.
///
/// # Errors
///
/// Fails, listing every problem, when the license of a crate cannot be written.
fn notices(
    own: &str,
    linked: &BTreeSet<(String, String)>,
    crates: &BTreeMap<(String, String), Crate>,
    apache: &str,
) -> Result<String, Failure> {
    let mut text = own.trim_end().to_owned();
    text.push_str("\n\nThe binary of this archive links the third-party crates below.\n");
    let mut problems = Vec::new();
    for key in linked {
        let (name, version) = key;
        let entry = crates
            .get(key)
            .ok_or_else(|| "is not in `cargo metadata`".to_owned())
            .and_then(|found| entry(name, version, found, apache));
        match entry {
            Ok(entry) => text.push_str(&entry),
            Err(problem) => problems.push(format!("{name} {version}: {problem}")),
        }
    }
    Failure::from_problems("release-notices", &problems)?;
    Ok(text)
}

/// The entries of the libraries inside the files of the interface, which `ui/scripts/libraries.ts`
/// lists, sorted by name, with their licenses.
///
/// # Errors
///
/// Fails when there is none, or one lacks its name, version, license or the text of it.
fn libraries(list: &Json) -> Result<String, Failure> {
    let mut text =
        "\nThe interface inside the binary holds the third-party libraries below.\n".to_owned();
    for library in list.items() {
        let part = |key: &str| {
            let value = library.get(key).and_then(Json::as_str).unwrap_or_default();
            if value.is_empty() {
                return Err(Failure::new(format!("a library of the UI has no `{key}`")));
            }
            Ok(value)
        };
        let texts = [part("text")?.to_owned()];
        text += &written(
            part("name")?,
            part("version")?,
            part("license")?,
            &[],
            &texts,
        );
    }
    if list.items().is_empty() {
        return Err(Failure::new("the list of the libraries of the UI is empty"));
    }
    Ok(text)
}

/// The entry of one crate: name, version, license, copyright lines and license texts.
fn entry(name: &str, version: &str, found: &Crate, apache: &str) -> Result<String, String> {
    let texts = licenses::texts(&found.license, &found.dir, apache)?;
    Ok(written(
        name,
        version,
        &found.license,
        &found.authors,
        &texts,
    ))
}

/// Writes the entry of a package with the `texts` of its `license`.
fn written(
    name: &str,
    version: &str,
    license: &str,
    authors: &[String],
    texts: &[String],
) -> String {
    let mut entry = format!("\n{RULE}\n{name} {version}\nLicense: {license}\n");
    let copyright = licenses::copyright_lines(texts);
    for line in &copyright {
        let _ = writeln!(entry, "{line}");
    }
    if copyright.is_empty() {
        entry.push_str("The package states no copyright line.\n");
        if !authors.is_empty() {
            let _ = writeln!(entry, "Authors: {}", authors.join(", "));
        }
    }
    for text in texts {
        let _ = write!(entry, "{TEXT_RULE}\n{}\n", text.trim_end());
    }
    entry
}

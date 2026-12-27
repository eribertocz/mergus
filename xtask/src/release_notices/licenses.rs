//! The license texts and copyright lines of a crate.

use std::fs;
use std::path::Path;

use crate::failure::Failure;
use crate::workspace;

/// The start of the names, in lower case, of the files that hold a license or a copyright.
const FILE_NAMES: [&str; 6] = [
    "license",
    "licence",
    "copying",
    "copyright",
    "unlicense",
    "notice",
];

/// The words that only the full text of a license holds, in lower case and with single
/// spaces, by SPDX identifier.
const MARKERS: [(&str, &str); 15] = [
    (
        "Apache-2.0",
        "terms and conditions for use, reproduction, and distribution",
    ),
    (
        "LLVM-exception",
        "llvm exceptions to the apache 2.0 license",
    ),
    ("MIT", "permission is hereby granted, free of charge"),
    ("MIT-0", "permission is hereby granted, free of charge"),
    ("BSD-2-Clause", "redistributions of source code must retain"),
    ("BSD-3-Clause", "neither the name of"),
    ("ISC", "permission to use, copy, modify, and"),
    // The ISC license goes on with a condition here, and a crate may hold only that one.
    ("0BSD", "fee is hereby granted. the software is provided"),
    ("Zlib", "altered source versions must be plainly marked"),
    ("Unicode-3.0", "unicode license v3"),
    ("MPL-2.0", "mozilla public license version 2.0"),
    ("BSL-1.0", "boost software license - version 1.0"),
    (
        "Unlicense",
        "this is free and unencumbered software released into the public domain",
    ),
    ("CC0-1.0", "cc0 1.0 universal"),
    // Only ever a choice beside an allowed license, as of `self_cell`: `cargo deny` refuses
    // a crate that needs it (MG-REQ-1746.1), and the notices give each license a crate names.
    (
        "GPL-2.0-only",
        "gnu general public license version 2, june 1991",
    ),
];

/// The license expression of a manifest in SPDX form: Cargo still accepts the old `/`
/// between two licenses, which means `OR`.
pub(super) fn spdx(license: &str) -> String {
    let parts: Vec<&str> = license.split('/').map(str::trim).collect();
    parts.join(" OR ")
}

/// The license and exception identifiers of an SPDX expression, in order.
fn identifiers(expression: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for word in expression.split([' ', '(', ')']) {
        if !matches!(word, "" | "OR" | "AND" | "WITH") && !found.contains(&word) {
            found.push(word);
        }
    }
    found
}

/// The texts of a crate: every license, copyright and notice file at the root of `dir`,
/// then the standard text of each license of `expression` that none of them holds. `apache`
/// is the text of the Apache License 2.0.
///
/// # Errors
///
/// Fails when the crate names no license, when a file cannot be read, or when no text of a
/// license it names is known.
pub(super) fn texts(expression: &str, dir: &Path, apache: &str) -> Result<Vec<String>, String> {
    let identifiers = identifiers(expression);
    if identifiers.is_empty() {
        return Err("names no license".to_owned());
    }
    let mut texts = files(dir).map_err(|failure| format!("{failure:?}"))?;
    for identifier in identifiers {
        let marker = MARKERS.iter().find(|(known, _)| *known == identifier);
        let Some((_, marker)) = marker else {
            return Err(format!("`{identifier}` is not a known license"));
        };
        if texts.iter().any(|text| folded(text).contains(marker)) {
            continue;
        }
        let standard = match identifier {
            "Apache-2.0" => apache,
            "MIT" => include_str!("texts/MIT.txt"),
            "Zlib" => include_str!("texts/Zlib.txt"),
            _ => return Err(format!("has no text of `{identifier}`")),
        };
        texts.push(standard.to_owned());
    }
    Ok(texts)
}

/// The license files at the root of `dir`, sorted by name. A byte that is not UTF-8, as in
/// an old Latin-1 file, is replaced.
fn files(dir: &Path) -> Result<Vec<String>, Failure> {
    let mut texts = Vec::new();
    for path in workspace::sorted_entries(dir)? {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if path.is_file() && FILE_NAMES.iter().any(|start| name.starts_with(start)) {
            let bytes = fs::read(&path).map_err(|error| Failure::io(&path, &error))?;
            texts.push(String::from_utf8_lossy(&bytes).replace("\r\n", "\n"));
        }
    }
    Ok(texts)
}

/// `text` in lower case with single spaces.
fn folded(text: &str) -> String {
    let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
    words.join(" ")
}

/// The copyright lines of `texts`, each once: the lines that start with `Copyright` or `©`
/// and name a year or a holder, not the sentences and templates of the licenses.
pub(super) fn copyright_lines(texts: &[String]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for line in texts.iter().flat_map(|text| text.lines()) {
        let line = line.trim_matches([' ', '\t', '*', '#', '/']);
        let lower = line.to_lowercase();
        let named = lower.starts_with("copyright (c)")
            || lower.starts_with("copyright ©")
            || lower.starts_with('©')
            || lower
                .strip_prefix("copyright ")
                .is_some_and(|rest| rest.starts_with(|first: char| first.is_ascii_digit()));
        let template = lower.contains("[yyyy]") || lower.contains("{yyyy}");
        if named && !template && !found.iter().any(|other| other == line) {
            found.push(line.to_owned());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::{copyright_lines, identifiers, spdx};

    #[test]
    fn mg_req_1631_the_old_separator_becomes_an_spdx_operator() {
        assert_eq!(spdx("MIT/Apache-2.0"), "MIT OR Apache-2.0");
        assert_eq!(spdx("MIT / Apache-2.0"), "MIT OR Apache-2.0");
        assert_eq!(spdx("MIT AND ISC"), "MIT AND ISC");
    }

    #[test]
    fn mg_req_1631_every_license_of_an_expression_is_named_once() {
        assert_eq!(
            identifiers("(MIT OR Apache-2.0 WITH LLVM-exception) AND MIT"),
            ["MIT", "Apache-2.0", "LLVM-exception"]
        );
        assert!(identifiers("").is_empty());
    }

    #[test]
    fn mg_req_1631_copyright_lines_leave_out_sentences_and_templates() {
        let text = "Copyright (c) 2024 A\n  Copyright 2020 B\nCopyright [yyyy] [name]\n\
                    copyright notice that is included\nCopyright (c) 2024 A\n";
        assert_eq!(
            copyright_lines(&[text.to_owned()]),
            ["Copyright (c) 2024 A", "Copyright 2020 B"]
        );
    }
}

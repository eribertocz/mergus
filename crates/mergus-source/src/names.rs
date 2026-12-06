//! The raw names of the columns of a file (MG-REQ-0455).

use std::collections::BTreeMap;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// The longest raw name, in characters (MG-REQ-0305).
const LONGEST: usize = 63;

/// One column of a file: its name in the file and its raw name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawColumn {
    /// The name in the file, such as `Customer Name`.
    pub original: String,
    /// The raw name, such as `customer_name`.
    pub raw: String,
}

/// Two names of one file give the same raw name; the table fails (`MG-0415`,
/// MG-REQ-0455.2).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "file `{file}` has columns `{first}` and `{second}`, which both give the raw name `{raw}`; \
     add a `rename` entry for one of them to the table"
)]
pub struct NameClash {
    /// The file, by its path relative to the location.
    pub file: String,
    /// The first name, in the file's order.
    pub first: String,
    /// The second name.
    pub second: String,
    /// The raw name both give.
    pub raw: String,
}

impl NameClash {
    /// Returns the `MG-####` code of the error (MG-REQ-0008).
    #[must_use]
    pub fn code(&self) -> &'static str {
        "MG-0415"
    }
}

/// The raw name of `name`, a name in a file (MG-REQ-0455.1): Unicode NFKD with combining
/// marks removed, lowercase, every run of characters outside `a-z0-9` replaced by `_`,
/// leading and trailing `_` removed, `c_` prefixed when the result is empty or starts with a
/// digit, and cut to 63 characters. The result matches `^[a-z][a-z0-9_]{0,62}$`.
#[must_use]
pub fn raw_name(name: &str) -> String {
    let lower: String = name
        .nfkd()
        .filter(|character| !is_combining_mark(*character))
        .flat_map(char::to_lowercase)
        .collect();
    let mut joined = String::new();
    let mut gap = false;
    for character in lower.chars() {
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            if gap && !joined.is_empty() {
                joined.push('_');
            }
            gap = false;
            joined.push(character);
        } else {
            gap = true;
        }
    }
    if !joined.starts_with(|character: char| character.is_ascii_lowercase()) {
        joined.insert_str(0, "c_");
    }
    joined.chars().take(LONGEST).collect()
}

/// The raw columns of one file, `names` in the file's order: each by `rename` when listed
/// there, else by [`raw_name`] (MG-REQ-0455.1).
///
/// # Errors
///
/// Fails with a [`NameClash`] naming `file` when two names give the same raw name
/// (MG-REQ-0455.2).
pub fn raw_columns(
    file: &str,
    names: &[String],
    rename: &BTreeMap<String, String>,
) -> Result<Vec<RawColumn>, NameClash> {
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    let mut columns = Vec::with_capacity(names.len());
    for name in names {
        let raw = rename.get(name).cloned().unwrap_or_else(|| raw_name(name));
        if let Some(first) = seen.insert(raw.clone(), name) {
            return Err(NameClash {
                file: file.to_owned(),
                first: first.to_owned(),
                second: name.clone(),
                raw,
            });
        }
        columns.push(RawColumn {
            original: name.clone(),
            raw,
        });
    }
    Ok(columns)
}

/// The comment of each raw column: its name as first found in a file, the files taken in
/// the order given (MG-REQ-0455.3).
#[must_use]
pub fn column_comments<'a>(
    files: impl IntoIterator<Item = &'a [RawColumn]>,
) -> BTreeMap<String, String> {
    let mut comments = BTreeMap::new();
    for column in files.into_iter().flatten() {
        comments
            .entry(column.raw.clone())
            .or_insert_with(|| column.original.clone());
    }
    comments
}

//! How names compare, and the name of a proposed table (MG-REQ-0464.1, MG-REQ-0464.2).

use std::collections::BTreeMap;

use icu_normalizer::DecomposingNormalizerBorrowed;

use super::FoundTable;

/// The most characters of a table name.
const LONGEST: usize = 63;

/// `name` as it is compared: in lower case, without accents, each run of spaces, `_`, `-` and
/// `.` as one space, and none of them at its ends.
fn compared(name: &str) -> String {
    let lower = name.to_lowercase();
    let decomposed = DecomposingNormalizerBorrowed::new_nfd().normalize(&lower);
    decomposed
        .chars()
        .filter(|character| !('\u{300}'..='\u{36f}').contains(character))
        .collect::<String>()
        .split(|character: char| character.is_whitespace() || "_-.".contains(character))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// What tells each of `columns` apart: its name as it is compared, and how many before it in
/// the same file compare equal, for those are other columns.
pub(super) fn keys(columns: &[(String, Option<String>)]) -> Vec<(String, usize)> {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    columns
        .iter()
        .map(|(name, _)| {
            let name = compared(name);
            let count = seen.entry(name.clone()).or_default();
            *count += 1;
            (name, *count - 1)
        })
        .collect()
}

/// A name for the table of `members` that none of `taken` is: that of `folder` when it is
/// given, else the longest text the names of the files share, or that of the first file.
pub(super) fn table_name(folder: Option<&str>, members: &[&FoundTable], taken: &[&str]) -> String {
    let stems: Vec<String> = members.iter().map(|file| stem(file)).collect();
    let first = stems.first().map(String::as_str).unwrap_or_default();
    let shared = folder.map_or_else(|| longest_shared(&stems), str::to_owned);
    // One letter that the names share by chance names nothing.
    let name = written(&shared)
        .filter(|name| name.len() > 1)
        .or_else(|| written(first))
        .unwrap_or_else(|| "files".to_owned());
    if !taken.contains(&name.as_str()) {
        return name;
    }
    (2_usize..)
        .map(|number| {
            let end = format!("_{number}");
            let short: String = name.chars().take(LONGEST - end.len()).collect();
            format!("{short}{end}")
        })
        .find(|name| !taken.contains(&name.as_str()))
        .unwrap_or_default()
}

/// The name of `file` without its folder and its extension.
fn stem(file: &FoundTable) -> String {
    let name = file.path.rsplit('/').next().unwrap_or(&file.path);
    let stem = name.split_once('.').map_or(name, |(stem, _)| stem);
    compared(stem)
}

/// `text` as a table name: letters, digits and `_`, the first a letter; `None` without any.
fn written(text: &str) -> Option<String> {
    let text = compared(text);
    let mut name = String::new();
    for character in text.chars() {
        if character.is_ascii_alphanumeric() {
            name.push(character);
        } else if !name.is_empty() && !name.ends_with('_') {
            name.push('_');
        }
    }
    let name = name.trim_start_matches(|character: char| !character.is_ascii_lowercase());
    let name: String = name.chars().take(LONGEST).collect();
    let name = name.trim_end_matches('_');
    (!name.is_empty()).then(|| name.to_owned())
}

/// The longest text that all of `names` hold, the first in the first name on a tie.
fn longest_shared(names: &[String]) -> String {
    let Some((first, others)) = names.split_first() else {
        return String::new();
    };
    let starts: Vec<usize> = first.char_indices().map(|(at, _)| at).collect();
    let ends: Vec<usize> = starts
        .iter()
        .skip(1)
        .copied()
        .chain([first.len()])
        .collect();
    let mut longest = "";
    for (place, start) in starts.iter().enumerate() {
        for end in &ends[place..] {
            let text = &first[*start..*end];
            if !others.iter().all(|name| name.contains(text)) {
                break;
            }
            if text.chars().count() > longest.chars().count() {
                longest = text;
            }
        }
    }
    longest.to_owned()
}

#[cfg(test)]
mod tests {
    use super::{compared, longest_shared, written};

    #[test]
    fn mg_req_0464_1_names_compare_without_case_accents_or_separators() {
        for name in [
            "Año Fiscal",
            " año_fiscal ",
            "ANO--FISCAL.",
            "an\u{303}o  fiscal",
        ] {
            assert_eq!(compared(name), "ano fiscal", "{name}");
        }
        assert_ne!(compared("Monto"), compared("Montos"));
    }

    #[test]
    fn mg_req_0464_2_a_name_is_one_of_a_table() {
        assert_eq!(written("2026 Ventas (Año)").as_deref(), Some("ventas_ano"));
        assert_eq!(written("2026"), None);
        assert_eq!(written(&"a".repeat(80)).map(|name| name.len()), Some(63));
        let shared = |names: &[&str]| {
            longest_shared(
                &names
                    .iter()
                    .map(|name| (*name).to_owned())
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(shared(&["ventas ene", "ventas feb"]), "ventas ");
        assert_eq!(shared(&["ene ventas", "ventas feb"]), "ventas");
        assert_eq!(shared(&["ab cd", "cd-ab"]), "ab");
    }
}

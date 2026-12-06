//! The globs of a file table (MG-REQ-0452.1).

/// Whether `path`, relative to the location and separated by `/`, matches `glob`.
///
/// Both are split on `/`. A segment `**` matches zero or more whole segments; in any other
/// segment `*` matches any run of characters, `?` one character and `[...]` one character
/// of a set, all within one segment. Matching is case-sensitive.
pub(crate) fn matches(glob: &str, path: &str) -> bool {
    let globs: Vec<&str> = glob.split('/').collect();
    let names: Vec<&str> = path.split('/').collect();
    segments(&globs, &names)
}

fn segments(globs: &[&str], names: &[&str]) -> bool {
    match globs.split_first() {
        None => names.is_empty(),
        Some((&"**", rest)) => (0..=names.len()).any(|skip| segments(rest, &names[skip..])),
        Some((glob, rest)) => match names.split_first() {
            Some((name, others)) => {
                let glob: Vec<char> = glob.chars().collect();
                let name: Vec<char> = name.chars().collect();
                segment(&glob, &name) && segments(rest, others)
            }
            None => false,
        },
    }
}

/// Whether one name matches one segment of a glob.
fn segment(glob: &[char], name: &[char]) -> bool {
    match glob.split_first() {
        None => name.is_empty(),
        Some(('*', rest)) => (0..=name.len()).any(|skip| segment(rest, &name[skip..])),
        Some(('?', rest)) => name
            .split_first()
            .is_some_and(|(_, others)| segment(rest, others)),
        Some(('[', rest)) => match (set_end(rest), name.split_first()) {
            (Some(end), Some((first, others))) => {
                in_set(&rest[..end], *first) && segment(&rest[end + 1..], others)
            }
            (Some(_), None) => false,
            (None, _) => literal('[', rest, name),
        },
        Some((character, rest)) => literal(*character, rest, name),
    }
}

fn literal(character: char, rest: &[char], name: &[char]) -> bool {
    name.split_first()
        .is_some_and(|(first, others)| *first == character && segment(rest, others))
}

/// The index of the `]` that closes a set whose `[` came just before `rest`; a `]` right
/// after the `[` belongs to the set. `None` when nothing closes it: the `[` is then literal.
fn set_end(rest: &[char]) -> Option<usize> {
    rest.iter()
        .enumerate()
        .skip(1)
        .find(|(_, character)| **character == ']')
        .map(|(index, _)| index)
}

/// Whether `character` is in the set `members`: single characters and ranges `a-z`.
fn in_set(members: &[char], character: char) -> bool {
    let mut index = 0;
    while let Some(&low) = members.get(index) {
        match (members.get(index + 1), members.get(index + 2)) {
            (Some('-'), Some(&high)) => {
                if (low..=high).contains(&character) {
                    return true;
                }
                index += 3;
            }
            _ => {
                if low == character {
                    return true;
                }
                index += 1;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn globs_match_within_and_across_levels() {
        assert!(matches("orders/*.csv", "orders/a.csv"));
        assert!(!matches("orders/*.csv", "orders/2026/a.csv"));
        assert!(matches("orders/?.csv", "orders/a.csv"));
        assert!(!matches("orders/?.csv", "orders/ab.csv"));
        assert!(matches("**/orders_*.csv.gz", "orders_1.csv.gz"));
        assert!(matches("archive/**/o.csv", "archive/o.csv"));
        assert!(matches("archive/**/o.csv", "archive/2025/12/o.csv"));
        assert!(matches("o[0-9].csv", "o7.csv"));
        assert!(matches("o[ab].csv", "ob.csv"));
        assert!(!matches("o[ab].csv", "oc.csv"));
        assert!(matches("o[].csv", "o[].csv"));
        assert!(matches("o[]].csv", "o].csv"));
        assert!(matches("o[.csv", "o[.csv"));
        assert!(!matches("Orders/*.csv", "orders/a.csv"));
        assert!(matches("legacy/data.txt", "legacy/data.txt"));
        assert!(!matches("legacy/data.txt", "legacy/data.txt.gz"));
        assert!(matches("*", "é.csv"));
    }
}

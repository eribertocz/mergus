//! The patterns of `not_null`: a DuckDB `GLOB` pattern, matched as `SELECT * GLOB '<pattern>'`
//! matches but without case (MG-REQ-0806.2).

/// Whether the column `name` matches `pattern`: `*` any run of characters, `?` one character,
/// `[a-z]` one of a set, `[!a-z]` one outside it, and `\` makes the next character literal.
#[must_use]
pub fn matches_column(pattern: &str, name: &str) -> bool {
    let characters = |text: &str| -> Vec<char> { text.to_ascii_lowercase().chars().collect() };
    matches(&characters(pattern), &characters(name))
}

/// DuckDB's `GLOB`. When a character does not match, only the last `*` can take one more.
fn matches(pattern: &[char], name: &[char]) -> bool {
    let (mut pattern, mut name) = (pattern, name);
    let mut star: Option<(&[char], &[char])> = None;
    loop {
        if let Some(rest) = pattern.strip_prefix(&['*']) {
            star = Some((rest, name));
            pattern = rest;
            continue;
        }
        let Some((first, tail)) = name.split_first() else {
            return pattern.is_empty();
        };
        if let Some(rest) = one(pattern, *first) {
            (pattern, name) = (rest, tail);
            continue;
        }
        let Some((after, taken)) = star else {
            return false;
        };
        let taken = taken.get(1..).unwrap_or_default();
        star = Some((after, taken));
        (pattern, name) = (after, taken);
    }
}

/// The rest of `pattern` when its first element, which is not `*`, matches `character`.
fn one(pattern: &[char], character: char) -> Option<&[char]> {
    let (first, rest) = pattern.split_first()?;
    match first {
        '?' => Some(rest),
        '[' => set(rest, character),
        '\\' => rest
            .split_first()
            .filter(|(literal, _)| **literal == character)
            .map(|(_, rest)| rest),
        literal => (*literal == character).then_some(rest),
    }
}

/// The pattern after the set that starts `pattern`, just after its `[`, when `character` is in
/// the set; `None` when it is not, or when no `]` closes the set. A `]` that is its first
/// member is literal, and so is a `-` that is its first or last one.
fn set(pattern: &[char], character: char) -> Option<&[char]> {
    let (inverted, mut rest) = match pattern.strip_prefix(&['!']) {
        Some(rest) => (true, rest),
        None => (false, pattern),
    };
    let mut found = false;
    let mut first = true;
    loop {
        let (member, after) = rest.split_first()?;
        if *member == ']' && !first {
            return (found != inverted).then_some(after);
        }
        first = false;
        rest = match after {
            ['-', last, after @ ..] if *last != ']' => {
                found |= (*member..=*last).contains(&character);
                after
            }
            _ => {
                found |= *member == character;
                after
            }
        };
    }
}

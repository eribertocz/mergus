//! One name instead of another in the text of a declaration, which keeps everything else as the
//! person wrote it: comments, order and quotes.

use crate::pauta::yaml::{Node, Written, read};

use super::same;

/// A name as a declaration writes it: its line, from 1, and its text.
pub(super) type Place = (usize, String);

/// Every place where `document` names the table `name`: its own name, those of its inputs, and
/// those of the tables that its checks look in.
pub(super) fn names(document: &Node, name: &str) -> Vec<Place> {
    let inputs = document.get("inputs").map_or(&[][..], Node::entries).iter();
    let inputs = inputs.map(|input| input.value.get("from").unwrap_or(&input.value));
    let checks = document.get("checks").map_or(&[][..], Node::items).iter();
    let checks = checks.filter_map(|check| check.get("to")?.get("table"));
    let all = document.get("name").into_iter().chain(inputs).chain(checks);
    all.filter_map(|node| Some((node.line, node.text().filter(|text| same(text, name))?)))
        .map(|(line, text)| (line, text.to_owned()))
        .collect()
}

/// Every place where the code of `document` is the file `written`.
pub(super) fn code(document: &Node, written: &str) -> Vec<Place> {
    let codes = document.get("code").map_or(&[][..], Node::entries).iter();
    codes
        .map(|code| code.value.get("file").unwrap_or(&code.value))
        .filter(|node| node.text() == Some(written))
        .map(|node| (node.line, written.to_owned()))
        .collect()
}

/// `text` with `new` in each of `places`.
///
/// # Errors
///
/// Fails with the line of a place whose name is not written there in a form that can be changed.
pub(super) fn replaced(text: &str, places: &[Place], new: &str) -> Result<String, usize> {
    let first = places.first().map_or(1, |(line, _)| *line);
    let before = read(text.as_bytes()).map_err(|unread| unread.line)?;
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_owned).collect();
    for (number, old) in places {
        let line = lines.get_mut(number.saturating_sub(1)).ok_or(*number)?;
        // Two places of one line may have the same name, which the first of them changed.
        if let Some(changed) = in_line(line, old, new) {
            *line = changed;
        }
    }
    let changed = lines.concat();
    let after = read(changed.as_bytes()).map_err(|_| first)?;
    let olds: Vec<&str> = places.iter().map(|(_, old)| old.as_str()).collect();
    let lines: Vec<usize> = places.iter().map(|(line, _)| *line).collect();
    if only_renamed((&before, &after), (&olds, &lines), new) {
        Ok(changed)
    } else {
        Err(first)
    }
}

/// `line` with `new` where the whole value `old` is; `None` when it is not there as it is.
fn in_line(line: &str, old: &str, new: &str) -> Option<String> {
    let is_edge = |character: Option<char>, more: &str| {
        character.is_none_or(|it| it.is_whitespace() || more.contains(it))
    };
    let mut changed = String::with_capacity(line.len());
    let mut rest = 0;
    for (at, _) in line.match_indices(old) {
        let before = line.get(..at)?.chars().next_back();
        let after = line.get(at + old.len()..)?.chars().next();
        if !is_edge(before, ":{,\"'") || !is_edge(after, ",}\"'") {
            continue;
        }
        changed.push_str(line.get(rest..at)?);
        let is_quoted = before.is_some_and(|it| "\"'".contains(it));
        let is_plain = |it: char| it.is_alphanumeric() || "._-/".contains(it);
        if is_quoted || new.chars().all(is_plain) {
            changed.push_str(new);
        } else {
            changed.push_str(&serde_json::Value::from(new).to_string());
        }
        rest = at + old.len();
    }
    changed.push_str(line.get(rest..)?);
    (rest > 0).then_some(changed)
}

/// Whether `after` is `before` with `new` in each text of `olds` that begins on one of `lines`,
/// and nothing else.
fn only_renamed((before, after): (&Node, &Node), at: (&[&str], &[usize]), new: &str) -> bool {
    let (olds, lines) = at;
    match (&before.written, &after.written) {
        (Written::Text(old), Written::Text(text)) => {
            let is_named = olds.contains(&old.as_str()) && lines.contains(&before.line);
            text == if is_named { new } else { old }
        }
        (Written::List(old), Written::List(items)) => {
            let mut pairs = old.iter().zip(items);
            old.len() == items.len() && pairs.all(|pair| only_renamed(pair, at, new))
        }
        (Written::Map(old), Written::Map(entries)) => {
            let mut pairs = old.iter().zip(entries);
            old.len() == entries.len()
                && pairs.all(|(old, entry)| {
                    old.key == entry.key && only_renamed((&old.value, &entry.value), at, new)
                })
        }
        (old, value) => old == value,
    }
}

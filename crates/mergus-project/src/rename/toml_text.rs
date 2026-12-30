//! One key or one name instead of another in the text of a TOML file, which keeps everything else
//! as the person wrote it.

use serde_json::{Map, Value};

use crate::config::{key_line, toml_to_json};

/// What `text` says; `None` when it is not TOML.
pub(super) fn value(text: &str) -> Option<Value> {
    toml_to_json("", text).ok()
}

/// `text` with the key at `path`, a path of keys from the root, called `new`: in the headers of
/// its tables, or where the key is given its value.
///
/// # Errors
///
/// Fails with the line of the key when it is written in another form.
pub(super) fn key_renamed(text: &str, path: &[&str], new: &str) -> Result<String, usize> {
    let line = key_line(text, path).unwrap_or(1);
    let changed = text.split_inclusive('\n').enumerate().map(|(index, own)| {
        header(own, path, new)
            .or_else(|| (index + 1 == line).then(|| assignment(own, path, new))?)
            .unwrap_or_else(|| own.to_owned())
    });
    let changed: String = changed.collect();
    let mut expected = value(text).ok_or(line)?;
    let found = path.split_last().and_then(|(last, folders)| {
        let table = table_at(&mut expected, folders)?;
        let value = table.remove(*last)?;
        table.insert(new.to_owned(), value)
    });
    // `insert` gives what the key held before, which is nothing.
    if found.is_none() && value(&changed) == Some(expected) {
        Ok(changed)
    } else {
        Err(line)
    }
}

/// `text` with the key `name` of the table at `path` saying `new`: in its place, or on a line
/// after the header of the table.
///
/// # Errors
///
/// Fails with the line of the table when it is written in another form.
pub(super) fn named(text: &str, path: &[&str], new: &str) -> Result<String, usize> {
    let table = key_line(text, path).unwrap_or(1);
    let keys: Vec<&str> = path.iter().copied().chain(["name"]).collect();
    let own = format!("name = {}\n", Value::from(new));
    let named = key_line(text, &keys);
    let changed =
        text.split_inclusive('\n')
            .enumerate()
            .map(|(index, line)| match (named, index + 1) {
                (Some(named), at) if at == named => own.clone(),
                (None, at) if at == table => {
                    let end = if line.ends_with('\n') { "" } else { "\n" };
                    format!("{line}{end}{own}")
                }
                _ => line.to_owned(),
            });
    let changed: String = changed.collect();
    let mut expected = value(text).ok_or(table)?;
    let options = table_at(&mut expected, path).ok_or(table)?;
    options.insert("name".to_owned(), Value::from(new));
    if value(&changed) == Some(expected) {
        Ok(changed)
    } else {
        Err(table)
    }
}

/// The table at `path` of `value`.
fn table_at<'v>(value: &'v mut Value, path: &[&str]) -> Option<&'v mut Map<String, Value>> {
    let mut table = value;
    for key in path {
        table = table.get_mut(*key)?;
    }
    table.as_object_mut()
}

/// `line` with the key at `path` called `new`, when it is the header of its table or of one
/// inside it.
fn header(line: &str, path: &[&str], new: &str) -> Option<String> {
    let start = line.trim_start().strip_prefix('[')?;
    let end = start.rfind(']')?;
    let (inside, rest) = start.split_at_checked(end)?;
    let keys = keys_of(inside)?;
    let (last, folders) = path.split_last()?;
    let is_own = keys.len() >= path.len()
        && keys.iter().zip(folders).all(|(key, folder)| key == folder)
        && keys.get(folders.len()).is_some_and(|key| key == last);
    is_own.then(|| {
        let keys = keys.iter().enumerate().map(|(at, key)| {
            let renamed = at == folders.len();
            key_text(if renamed { new } else { key })
        });
        let keys: Vec<String> = keys.collect();
        format!("[{}{rest}", keys.join("."))
    })
}

/// `line`, which gives the key at `path` its value, with that key called `new`.
fn assignment(line: &str, path: &[&str], new: &str) -> Option<String> {
    let (key, value) = line.split_once('=')?;
    let mut keys = keys_of(key)?;
    let last = path.last()?;
    let own = keys.iter_mut().find(|key| key == last)?;
    new.clone_into(own);
    let keys: Vec<String> = keys.iter().map(|key| key_text(key)).collect();
    Some(format!("{} ={value}", keys.join(".")))
}

/// The keys of the dotted key `text`.
fn keys_of(text: &str) -> Option<Vec<String>> {
    let mut value = value(&format!("{text} = 0\n"))?;
    let mut keys = Vec::new();
    while let Value::Object(table) = value {
        let (key, inside) = table.into_iter().next()?;
        keys.push(key);
        value = inside;
    }
    Some(keys)
}

/// `key` as TOML writes it: in quotes when it has a character that a bare key cannot.
fn key_text(key: &str) -> String {
    let is_bare = |it: char| it.is_ascii_alphanumeric() || it == '_' || it == '-';
    if !key.is_empty() && key.chars().all(is_bare) {
        key.to_owned()
    } else {
        Value::from(key).to_string()
    }
}

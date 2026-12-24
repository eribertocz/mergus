//! The literal secrets of MG-REQ-0363, rejected by MG-REQ-0320, and the texts that hold one.

use toml::de::DeValue;

/// The key suffixes of MG-REQ-0363.3, in lowercase.
const SECRET_KEYS: [&str; 7] = [
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "private_key",
];

/// Returns whether the string `text`, held by `key`, is a literal secret (MG-REQ-0363). The
/// key of an array item is the key of its array; `None` when the value has no key.
pub(crate) fn is_literal_secret(key: Option<&str>, text: &str) -> bool {
    if text.starts_with("secret:") {
        return false;
    }
    has_url_password(text) || has_private_key(text) || key.is_some_and(|key| secret_key(key, text))
}

/// MG-REQ-0363.1: `<scheme>://<user>:<password>@`, with a password that is not empty.
fn has_url_password(text: &str) -> bool {
    let Some((scheme, rest)) = text.split_once("://") else {
        return false;
    };
    let mut scheme_chars = scheme.chars();
    let valid_scheme = scheme_chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && scheme_chars.all(|char| char.is_ascii_alphanumeric() || "+-.".contains(char));
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let user_info = authority.rsplit_once('@').map(|(user_info, _)| user_info);
    let password = user_info.and_then(|user_info| user_info.split_once(':'));
    valid_scheme && password.is_some_and(|(_, password)| !password.is_empty())
}

/// MG-REQ-0363.2: `-----BEGIN ` followed, on the same line, by `PRIVATE KEY-----`.
fn has_private_key(text: &str) -> bool {
    text.lines().any(|line| {
        line.split_once("-----BEGIN ")
            .is_some_and(|(_, rest)| rest.contains("PRIVATE KEY-----"))
    })
}

/// MG-REQ-0363.3: a key that ends with a secret word, without case, and a value.
fn secret_key(key: &str, text: &str) -> bool {
    let key = key.to_ascii_lowercase();
    !text.is_empty() && SECRET_KEYS.iter().any(|suffix| key.ends_with(suffix))
}

/// The texts to hide of `value`, an argument of the command line whose name is `key`: each
/// literal secret (MG-REQ-0363) that it is, or that it holds as a TOML value, and the password
/// of each URL anywhere in it. Empty when nothing looks like a secret.
#[must_use]
pub fn secrets_of(key: Option<&str>, value: &str) -> Vec<String> {
    let mut texts = Vec::new();
    if let Ok(parsed) = DeValue::parse(value) {
        strings(parsed.get_ref(), &mut texts);
    }
    if texts.is_empty() {
        texts.push(value.to_owned());
    }
    let mut found = Vec::new();
    for text in texts {
        let passwords = url_passwords(&text);
        if !passwords.is_empty() || is_literal_secret(key, &text) {
            found.push(text);
        }
        found.extend(passwords);
    }
    if !found.is_empty() {
        found.push(value.to_owned());
    }
    found
}

/// Adds to `texts` every string of `value`.
fn strings(value: &DeValue<'_>, texts: &mut Vec<String>) {
    match value {
        DeValue::String(text) => texts.push(text.to_string()),
        DeValue::Array(items) => items.iter().for_each(|item| strings(item.get_ref(), texts)),
        DeValue::Table(table) => table
            .values()
            .for_each(|item| strings(item.get_ref(), texts)),
        _ => {}
    }
}

/// The password of each `<scheme>://<user>:<password>@` anywhere in `text`.
fn url_passwords(text: &str) -> Vec<String> {
    text.match_indices("://")
        .filter(|(at, _)| text[..*at].ends_with(|last: char| last.is_ascii_alphanumeric()))
        .filter_map(|(at, _)| {
            let authority = text[at + 3..].split(['/', '?', '#']).next()?;
            let (user_info, _) = authority.rsplit_once('@')?;
            let (_, password) = user_info.split_once(':')?;
            (!password.is_empty()).then(|| password.to_owned())
        })
        .collect()
}

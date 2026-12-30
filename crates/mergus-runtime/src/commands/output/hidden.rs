//! The secrets of the command line, hidden in everything the command prints or writes
//! (MG-REQ-1002): an argument is not refused before it is reported.

use mergus_contracts::{Diagnostic, Text};
use mergus_project::{secrets_of, suggest_table_name, suggest_valid_name};

use super::Output;

/// The text in the place of a secret.
const PLACEHOLDER: &str = "<hidden>";

/// The texts of them that are secrets.
#[derive(Debug, Default)]
pub(super) struct Hidden {
    /// Every text to hide, the longest first.
    texts: Vec<String>,
}

impl Hidden {
    /// What to hide of the arguments `args`.
    fn of(args: &[String]) -> Self {
        let mut texts: Vec<String> = keyed(args)
            .filter_map(|(key, argument)| secret(key, argument))
            .flat_map(|(_, found)| found)
            .flat_map(|text| {
                // A text without a letter or a digit gives the same name as any other.
                let made = [suggest_valid_name, suggest_table_name];
                let made = made.map(|make| Some(make(&text)).filter(|name| *name != make("")));
                made.into_iter().flatten().chain([text])
            })
            .collect();
        texts.sort_by(|one, other| (other.len(), other).cmp(&(one.len(), one)));
        texts.dedup();
        Self { texts }
    }

    /// `text` without what is hidden.
    fn hide(&self, text: &str) -> String {
        self.texts
            .iter()
            .fold(text.to_owned(), |text, secret| without(&text, secret))
    }

    /// `text` with no value that holds one of these texts.
    fn text(&self, text: &Text) -> Text {
        text.rewritten(&|_, value| self.hide(value))
    }
}

/// The arguments `args`, each secret replaced by [`PLACEHOLDER`] and what names it kept.
pub(super) fn arguments(args: &[String]) -> Vec<String> {
    keyed(args)
        .map(|(key, argument)| match secret(key, argument) {
            Some((start, _)) => format!("{}{PLACEHOLDER}", &argument[..start]),
            None => argument.to_owned(),
        })
        .collect()
}

/// `argument`, the value of an option that names no secret, as [`arguments`] shows it.
pub(super) fn argument(argument: &str) -> String {
    arguments(&[argument.to_owned()]).concat()
}

/// Each argument of `args`, with the option before it, whose value it may be.
fn keyed(args: &[String]) -> impl Iterator<Item = (Option<&str>, &str)> {
    let before = std::iter::once(None).chain(args.iter().map(Some));
    before.zip(args).map(|(before, argument)| {
        let option = before.filter(|it| it.starts_with('-') && !it.contains('='));
        (option.map(String::as_str), argument.as_str())
    })
}

/// Where the secret of `argument`, the value of `key`, starts, and the texts to hide; `None`
/// when it looks like none. `--param=a=b` is the value `a=b` of `--param`, and the value `b`
/// of `a`.
fn secret<'a>(key: Option<&'a str>, argument: &'a str) -> Option<(usize, Vec<String>)> {
    let (mut key, mut start) = (key, 0);
    let mut found: Option<(usize, Vec<String>)> = None;
    loop {
        let value = &argument[start..];
        let name = key.map(|key| key.replace('-', "_"));
        let of_name = |text| secrets_of(name.as_deref(), text);
        let texts = of_name(value);
        if !texts.is_empty() {
            let (at, all) = found.get_or_insert_with(|| (start, Vec::new()));
            all.extend(texts);
            *at = start;
            // What the name says is a secret, whatever it holds, is hidden whole.
            if !of_name("x").is_empty() {
                return found;
            }
        }
        let Some((name, _)) = value.split_once('=').filter(|(name, _)| is_name(name)) else {
            return found;
        };
        key = Some(name);
        start += name.len() + 1;
    }
}

/// Whether `text` is the name of an option or of a parameter.
fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|char| char.is_alphanumeric() || "-_".contains(char))
}

/// `text` with each `secret` that is not a part of a longer word replaced by [`PLACEHOLDER`].
fn without(text: &str, secret: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    let mut end = 0;
    for (at, found) in text.match_indices(secret) {
        let after = at + found.len();
        let joined = |one: Option<char>, other: Option<char>| {
            let part = |char: Option<char>| char.is_some_and(char::is_alphanumeric);
            part(one) && part(other)
        };
        let starts = joined(text[..at].chars().next_back(), found.chars().next());
        let ends = joined(found.chars().next_back(), text[after..].chars().next());
        if !starts && !ends {
            shown.push_str(&text[end..at]);
            shown.push_str(PLACEHOLDER);
            end = after;
        }
    }
    shown.push_str(&text[end..]);
    shown
}

impl Output<'_> {
    /// Hides from then on the secrets of `args`, the arguments of the command.
    pub(crate) fn hide(&mut self, args: &[String]) {
        self.hidden = Hidden::of(args);
    }

    /// `diagnostic` without the secrets of the arguments.
    pub(super) fn shown(&self, diagnostic: &Diagnostic) -> Diagnostic {
        let mut shown = diagnostic.clone();
        if self.hidden.texts.is_empty() {
            return shown;
        }
        shown.message = self.hidden.text(&shown.message);
        shown.hint = shown.hint.as_ref().map(|hint| self.hidden.text(hint));
        for words in &mut shown.next {
            *words = arguments(words)
                .iter()
                .map(|word| self.hidden.hide(word))
                .collect();
        }
        shown
    }
}

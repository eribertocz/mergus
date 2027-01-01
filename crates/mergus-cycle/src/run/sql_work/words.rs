//! The words of a message.

/// `message` with each occurrence of `word` that is a whole word replaced by `by`: one that
/// no letter, digit or underscore precedes or follows.
pub(super) fn replace_word(message: &str, word: &str, by: &str) -> String {
    let in_word = |character: char| character.is_alphanumeric() || character == '_';
    if word.is_empty() {
        return message.to_owned();
    }
    let mut replaced = String::with_capacity(message.len());
    let mut rest = message;
    let mut before = None;
    while let Some(at) = rest.find(word) {
        let (head, tail) = rest.split_at(at);
        let after = &tail[word.len()..];
        let preceded = head.chars().next_back().or(before).is_some_and(in_word);
        let followed = after.chars().next().is_some_and(in_word);
        replaced.push_str(head);
        replaced.push_str(if preceded || followed { word } else { by });
        before = word.chars().next_back();
        rest = after;
    }
    replaced.push_str(rest);
    replaced
}

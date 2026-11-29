//! The non-deterministic functions a test may not use (MG-REQ-0804).

/// Names that read the clock or a random source without parentheses.
const BARE: [&str; 5] = [
    "current_date",
    "current_time",
    "current_timestamp",
    "localtime",
    "localtimestamp",
];

/// Functions that read the clock or a random source when called.
const CALLED: [&str; 8] = [
    "gen_random_uuid",
    "get_current_time",
    "get_current_timestamp",
    "now",
    "random",
    "today",
    "transaction_timestamp",
    "uuid",
];

/// Returns whether the word `word`, followed by a `(` when `called`, is a non-deterministic
/// function.
pub(crate) fn is_clock(word: &str, called: bool) -> bool {
    let lower = word.to_ascii_lowercase();
    BARE.contains(&lower.as_str()) || (called && CALLED.contains(&lower.as_str()))
}

/// Returns the first non-deterministic function of the SQL text `sql`, as written. String
/// literals, quoted identifiers and comments are skipped.
pub(crate) fn first_clock(sql: &str) -> Option<String> {
    let chars: Vec<char> = sql.chars().collect();
    let mut at = 0;
    while let Some(&c) = chars.get(at) {
        if c == '\'' || c == '"' {
            at = skip_quoted(&chars, at, c);
        } else if c == '-' && chars.get(at + 1) == Some(&'-') {
            at = skip_while(&chars, at, |c| c != '\n');
        } else if c.is_alphabetic() || c == '_' {
            let end = skip_while(&chars, at, |c| c.is_alphanumeric() || c == '_' || c == '$');
            let word: String = chars[at..end].iter().collect();
            let after = skip_while(&chars, end, char::is_whitespace);
            if is_clock(&word, chars.get(after) == Some(&'(')) {
                return Some(word);
            }
            at = end;
        } else if c == '$' || c.is_ascii_digit() {
            at = skip_while(&chars, at + 1, |c| c.is_alphanumeric() || c == '_');
        } else {
            at += 1;
        }
    }
    None
}

fn skip_while(chars: &[char], mut at: usize, keep: impl Fn(char) -> bool) -> usize {
    while chars.get(at).is_some_and(|&c| keep(c)) {
        at += 1;
    }
    at
}

/// The index after the quoted text that opens with `quote` at `at`, a doubled quote being
/// part of it.
fn skip_quoted(chars: &[char], mut at: usize, quote: char) -> usize {
    at += 1;
    while let Some(&c) = chars.get(at) {
        if c == quote && chars.get(at + 1) == Some(&quote) {
            at += 2;
        } else if c == quote {
            return at + 1;
        } else {
            at += 1;
        }
    }
    at
}

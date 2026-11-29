//! The tokens of a `checks` entry.

/// One token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Token {
    /// A name, a pattern such as `*_id`, or `model.column`.
    Word(String),
    /// A number as written, with any letters after it, such as `6h`.
    Number(String),
    /// A single-quoted string, without its quotes and with `''` read as `'`.
    Text(String),
    /// One of `(`, `)`, `[`, `]`, `,`, `=` and `%`.
    Punct(char),
}

/// Splits `entry` into tokens, or returns `None` when it holds a character outside every
/// token or an unterminated string.
pub(crate) fn tokens(entry: &str) -> Option<Vec<Token>> {
    let chars: Vec<char> = entry.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while let Some(&first) = chars.get(at) {
        if first.is_whitespace() {
            at += 1;
            continue;
        }
        let (token, next) = if first == '\'' {
            text(&chars, at + 1)?
        } else if "()[],=%".contains(first) {
            (Token::Punct(first), at + 1)
        } else if first.is_ascii_digit() || (first == '-' && next_is_digit(&chars, at)) {
            let end = run(&chars, at + 1, |c| c.is_ascii_alphanumeric() || c == '.');
            (Token::Number(chars[at..end].iter().collect()), end)
        } else if first.is_ascii_alphabetic() || first == '_' || first == '*' {
            let end = run(&chars, at, |c| {
                c.is_ascii_alphanumeric() || c == '_' || c == '*' || c == '.'
            });
            (Token::Word(chars[at..end].iter().collect()), end)
        } else {
            return None;
        };
        tokens.push(token);
        at = next;
    }
    Some(tokens)
}

fn next_is_digit(chars: &[char], at: usize) -> bool {
    chars.get(at + 1).is_some_and(char::is_ascii_digit)
}

/// The index of the first character from `at` that `keep` refuses.
fn run(chars: &[char], at: usize, keep: impl Fn(char) -> bool) -> usize {
    let mut end = at;
    while chars.get(end).is_some_and(|&c| keep(c)) {
        end += 1;
    }
    end
}

/// Reads the string that starts after its opening quote at `at`.
fn text(chars: &[char], mut at: usize) -> Option<(Token, usize)> {
    let mut value = String::new();
    loop {
        match chars.get(at)? {
            '\'' if chars.get(at + 1) == Some(&'\'') => {
                value.push('\'');
                at += 2;
            }
            '\'' => return Some((Token::Text(value), at + 1)),
            other => {
                value.push(*other);
                at += 1;
            }
        }
    }
}

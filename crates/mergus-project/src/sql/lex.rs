//! The tokens of a SQL text, cut as DuckDB's lexer cuts them. The tree of the parser says what
//! a statement means but not where a step starts, ends or has a comment, so the steps of a
//! model are located on its tokens (MG-REQ-0671, MG-REQ-0677).

use super::name::unquoted;

/// What a token is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TokenKind {
    /// Whitespace.
    Space,
    /// A `--` comment, without its line ending.
    LineComment,
    /// A `/* */` comment, which may hold others.
    BlockComment,
    /// A string literal or a dollar-quoted text.
    Literal,
    /// A quoted name.
    Quoted,
    /// A keyword, a bare name or a number.
    Word,
    /// Any other character.
    Symbol(char),
}

/// One token: its kind and its bytes in the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Token {
    pub(crate) kind: TokenKind,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

impl Token {
    /// The text of the token in `text`.
    pub(crate) fn of<'a>(&self, text: &'a str) -> &'a str {
        text.get(self.start..self.end).unwrap_or("")
    }

    /// Whether the token is a comment.
    pub(crate) fn is_comment(&self) -> bool {
        matches!(self.kind, TokenKind::LineComment | TokenKind::BlockComment)
    }

    /// Whether the token is neither whitespace nor a comment.
    pub(crate) fn is_significant(&self) -> bool {
        self.kind != TokenKind::Space && !self.is_comment()
    }

    /// Whether the token is the keyword `word`, in any case.
    pub(crate) fn is_word(&self, text: &str, word: &str) -> bool {
        self.kind == TokenKind::Word && self.of(text).eq_ignore_ascii_case(word)
    }

    /// The name that the token is, without its quotes; `None` when it is none.
    pub(crate) fn name(&self, text: &str) -> Option<String> {
        let is_name = matches!(self.kind, TokenKind::Word | TokenKind::Quoted);
        is_name.then(|| unquoted(self.of(text)))
    }

    /// Whether the token is the character `symbol`.
    pub(crate) fn is_symbol(&self, symbol: char) -> bool {
        self.kind == TokenKind::Symbol(symbol)
    }

    /// Whether the byte `offset` is inside the token, past its first byte, and the token keeps
    /// its bytes: a literal or a quoted name.
    pub(crate) fn keeps(&self, offset: usize) -> bool {
        matches!(self.kind, TokenKind::Literal | TokenKind::Quoted)
            && self.start < offset
            && offset < self.end
    }
}

/// The tokens of `text`, in order and without gaps; `None` when a comment, a literal or a
/// quoted name does not end.
pub(crate) fn tokens(text: &str) -> Option<Vec<Token>> {
    let mut found = Vec::new();
    let mut start = 0;
    while let Some(first) = text.get(start..).and_then(|rest| rest.chars().next()) {
        let (kind, length) = token(&text[start..], first)?;
        found.push(Token {
            kind,
            start,
            end: start + length,
        });
        start += length;
    }
    Some(found)
}

/// The kind and the length of the token `rest` starts with, `first` being its first character.
fn token(rest: &str, first: char) -> Option<(TokenKind, usize)> {
    if first.is_whitespace() {
        return Some((TokenKind::Space, run(rest, char::is_whitespace)));
    }
    if rest.starts_with("--") {
        let length = run(rest, |character| !matches!(character, '\n' | '\r'));
        return Some((TokenKind::LineComment, length));
    }
    if rest.starts_with("/*") {
        return Some((TokenKind::BlockComment, block_comment(rest)?));
    }
    match first {
        '\'' => return Some((TokenKind::Literal, quoted(rest, '\'', false)?)),
        '"' => return Some((TokenKind::Quoted, quoted(rest, '"', false)?)),
        'e' | 'E' if rest[1..].starts_with('\'') => {
            return Some((TokenKind::Literal, 1 + quoted(&rest[1..], '\'', true)?));
        }
        '$' => {
            if let Some(tag) = dollar_tag(rest) {
                let end = rest[tag.len()..].find(tag)?;
                return Some((TokenKind::Literal, end + 2 * tag.len()));
            }
        }
        _ => {}
    }
    if is_word(first) {
        return Some((TokenKind::Word, run(rest, |c| is_word(c) || c == '$')));
    }
    Some((TokenKind::Symbol(first), first.len_utf8()))
}

/// Whether `character` may be in a bare name or a number.
fn is_word(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_' || !character.is_ascii()
}

/// The length of the longest start of `rest` whose characters are all `wanted`.
fn run(rest: &str, wanted: impl Fn(char) -> bool) -> usize {
    rest.find(|character| !wanted(character))
        .unwrap_or(rest.len())
}

/// The length of the comment `rest` starts with, those inside it included.
fn block_comment(rest: &str) -> Option<usize> {
    let mut depth = 0_usize;
    let mut at = 0;
    loop {
        let left = rest.get(at..)?;
        if left.starts_with("/*") {
            depth += 1;
            at += 2;
        } else if left.starts_with("*/") {
            depth -= 1;
            at += 2;
            if depth == 0 {
                return Some(at);
            }
        } else {
            at += left.chars().next()?.len_utf8();
        }
    }
}

/// The length of the text between two `quote` that `rest` starts with, a doubled `quote`
/// included, and with `escapes` a character after `\` too.
fn quoted(rest: &str, quote: char, escapes: bool) -> Option<usize> {
    let mut characters = rest.char_indices().skip(1).peekable();
    while let Some((at, character)) = characters.next() {
        if escapes && character == '\\' {
            characters.next();
        } else if character == quote && characters.next_if(|(_, next)| *next == quote).is_none() {
            return Some(at + 1);
        }
    }
    None
}

/// The tag `$<name>$` or `$$` that `rest` starts with, which opens a dollar-quoted text; a
/// parameter such as `$run_date` has none.
fn dollar_tag(rest: &str) -> Option<&str> {
    let name = run(&rest[1..], is_word);
    let starts_with_digit = rest[1..].starts_with(|first: char| first.is_ascii_digit());
    (!starts_with_digit && rest[1 + name..].starts_with('$')).then(|| &rest[..name + 2])
}

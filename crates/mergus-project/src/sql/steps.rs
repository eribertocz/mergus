//! The steps of a `.sql` model, read from its text and written in its one canonical form
//! (MG-REQ-0671, MG-REQ-0677).

use super::lex::{Token, TokenKind, tokens};
use super::name::unquoted;
use crate::ModelLanguage;

/// The keywords of a step that belong to it beside its name and its text (MG-REQ-0677.5).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StepHeader {
    /// The names of its column list, as written.
    pub columns: Vec<String>,
    /// `true` for `MATERIALIZED`, `false` for `NOT MATERIALIZED`.
    pub materialized: Option<bool>,
}

/// One step of a model as its file writes it (MG-REQ-0671).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrittenStep {
    /// Its name. The last step of a `.sql` model is `_step<N>`, which its file does not write
    /// (MG-REQ-0672.2).
    pub name: String,
    /// The language of its model, which gives its engine.
    pub language: ModelLanguage,
    /// The comment before it, without its markers, its lines separated by `\n`.
    pub title: Option<String>,
    /// Its text: for a `.sql` model, without its common indentation and trailing blank lines.
    pub text: String,
    /// What a `.sql` model writes between its name and its text.
    pub header: StepHeader,
}

/// A step and where its file writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Located {
    pub(crate) step: WrittenStep,
    /// The byte offset of its name, or of the first token of the last step.
    pub(crate) at: usize,
}

/// Why the steps of a text cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unread {
    /// The text starts with `WITH RECURSIVE`, at this byte offset (MG-REQ-0671.3).
    Recursive(usize),
    /// The text holds no statement (MG-REQ-0671.4).
    Empty,
    /// The text is not a list of steps: DuckDB does not parse it either.
    Malformed,
}

/// The name Mergus gives the step at `position`, from 1 (MG-REQ-0672).
pub(crate) fn automatic(position: usize) -> String {
    format!("_step{position}")
}

/// The steps of the `.sql` model whose text is `text`, in order, each with its place.
pub(crate) fn locate(text: &str) -> Result<Vec<Located>, Unread> {
    let mut reader = Reader {
        text,
        tokens: tokens(text).ok_or(Unread::Malformed)?,
        next: 0,
        comments: Vec::new(),
    };
    while reader.peek().is_some_and(|token| token.is_symbol(';')) {
        reader.next += 1;
    }
    let first = reader.peek().ok_or(Unread::Empty)?;
    let mut steps = Vec::new();
    if first.is_word(text, "WITH") {
        reader.next += 1;
        if reader.peek().is_some_and(|t| t.is_word(text, "RECURSIVE")) {
            return Err(Unread::Recursive(first.start));
        }
        loop {
            steps.push(reader.common_table().ok_or(Unread::Malformed)?);
            if !reader.takes_symbol(',') || reader.starts_query() {
                break;
            }
        }
    }
    let position = steps.len() + 1;
    steps.push(reader.last(position).ok_or(Unread::Malformed)?);
    Ok(steps)
}

/// A read of the tokens of a text, which gathers the comments between the steps.
struct Reader<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    next: usize,
    /// The lines of the comments read since the last step.
    comments: Vec<String>,
}

impl<'a> Reader<'a> {
    /// Moves to the next significant token and returns it, gathering the comments before it.
    fn peek(&mut self) -> Option<Token> {
        while let Some(token) = self.tokens.get(self.next).copied() {
            if token.is_significant() {
                return Some(token);
            }
            if token.is_comment() {
                self.comments.extend(comment_lines(&token, self.text));
            }
            self.next += 1;
        }
        None
    }

    fn take(&mut self) -> Option<Token> {
        let token = self.peek()?;
        self.next += 1;
        Some(token)
    }

    fn takes_symbol(&mut self, symbol: char) -> bool {
        let found = self.peek().is_some_and(|token| token.is_symbol(symbol));
        self.next += usize::from(found);
        found
    }

    fn takes_word(&mut self, word: &str) -> bool {
        let text = self.text;
        let found = self.peek().is_some_and(|token| token.is_word(text, word));
        self.next += usize::from(found);
        found
    }

    /// Whether what follows is the final query and not another step: DuckDB accepts a comma
    /// after the last common table expression.
    fn starts_query(&mut self) -> bool {
        let text = self.text;
        self.peek().is_some_and(|token| {
            token.is_symbol('(')
                || ["SELECT", "FROM", "VALUES", "TABLE", "PIVOT", "UNPIVOT"]
                    .iter()
                    .any(|word| token.is_word(text, word))
        })
    }

    /// The title made of the comments gathered (MG-REQ-0677.6).
    fn title(&mut self) -> Option<String> {
        let lines = std::mem::take(&mut self.comments);
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// Reads `<name>[(<columns>)] AS [[NOT] MATERIALIZED] (<text>)`.
    fn common_table(&mut self) -> Option<Located> {
        let name = self.take()?;
        if !matches!(name.kind, TokenKind::Word | TokenKind::Quoted) {
            return None;
        }
        let mut header = StepHeader::default();
        if self.takes_symbol('(') {
            loop {
                header.columns.push(self.take()?.of(self.text).to_owned());
                if self.takes_symbol(')') {
                    break;
                }
                self.takes_symbol(',').then_some(())?;
            }
        }
        self.takes_word("AS").then_some(())?;
        if self.takes_word("NOT") {
            self.takes_word("MATERIALIZED").then_some(())?;
            header.materialized = Some(false);
        } else if self.takes_word("MATERIALIZED") {
            header.materialized = Some(true);
        }
        self.takes_symbol('(').then_some(())?;
        let inside = self.enclosed()?;
        Some(Located {
            step: WrittenStep {
                name: unquoted(name.of(self.text)),
                language: ModelLanguage::Sql,
                title: self.title(),
                text: normal(inside, true),
                header,
            },
            at: name.start,
        })
    }

    /// The text up to the `)` that closes the `(` just read, which it passes.
    fn enclosed(&mut self) -> Option<&'a str> {
        let start = self.tokens.get(self.next)?.start;
        let mut depth = 0_usize;
        loop {
            let token = self.tokens.get(self.next).copied()?;
            self.next += 1;
            if token.is_symbol('(') {
                depth += 1;
            } else if token.is_symbol(')') {
                if depth == 0 {
                    let text = self.text;
                    return text.get(start..token.start);
                }
                depth -= 1;
            }
        }
    }

    /// The last step: what is left of the text, without its final `;` (MG-REQ-0677.2). A
    /// comment after it belongs to it (MG-REQ-0677.6).
    fn last(&mut self, position: usize) -> Option<Located> {
        let first = self.peek()?;
        let line = self.text[..first.start]
            .rfind('\n')
            .map_or(0, |newline| newline + 1);
        let whole_line = self.text[line..first.start].trim().is_empty();
        let start = if whole_line { line } else { first.start };
        let rest = &self.tokens[self.next..];
        let ends = rest
            .iter()
            .rposition(|token| token.is_significant() && !token.is_symbol(';'))
            .and_then(|last| rest.get(last))?
            .end;
        let after: String = rest
            .iter()
            .filter(|token| token.start >= ends && !token.is_symbol(';'))
            .map(|token| token.of(self.text))
            .collect();
        let text = format!("{}{after}", &self.text[start..ends]);
        Some(Located {
            step: WrittenStep {
                name: automatic(position),
                language: ModelLanguage::Sql,
                title: self.title(),
                text: normal(&text, !whole_line),
                header: StepHeader::default(),
            },
            at: first.start,
        })
    }
}

/// The lines of the comment `token` of `text`, without its markers (MG-REQ-0671.5).
pub(super) fn comment_lines(token: &Token, text: &str) -> Vec<String> {
    let text = token.of(text);
    let inside = match token.kind {
        TokenKind::LineComment => &text[2..],
        _ => &text[2..text.len() - 2],
    };
    title_lines(inside)
        .map(|line| line.strip_prefix(' ').unwrap_or(line).to_owned())
        .collect()
}

/// The lines of a title, without the whitespace at their end.
pub(super) fn title_lines(title: &str) -> impl Iterator<Item = &str> {
    title
        .split('\n')
        .flat_map(|line| line.trim_end().split('\r'))
        .map(str::trim_end)
}

/// One line of a text, and whether it starts inside a literal or a quoted name, whose bytes
/// are kept (MG-REQ-0677.2).
pub(super) struct Line<'a> {
    pub(super) text: &'a str,
    pub(super) kept: bool,
}

/// The lines of `text`, without the `\r` of a line ending that no literal holds.
pub(super) fn lines(text: &str) -> Vec<Line<'_>> {
    let tokens = tokens(text).unwrap_or_default();
    let inside = |offset: usize| tokens.iter().any(|token| token.keeps(offset));
    let mut start = 0;
    let mut found = Vec::new();
    for line in text.split('\n') {
        let end = start + line.len();
        let line = match line.strip_suffix('\r') {
            Some(shorter) if !inside(end) => shorter,
            _ => line,
        };
        let kept = inside(start);
        found.push(Line {
            text: if kept || !line.trim().is_empty() || inside(end) {
                line
            } else {
                ""
            },
            kept,
        });
        start = end + 1;
    }
    found
}

/// The form a step's text is stored in (MG-REQ-0677.2): lines ended by LF, without their
/// common indentation and without the blank lines around them. `inline` says that the text
/// starts in the middle of a line, so that the spaces before it indent nothing.
pub(crate) fn normal(text: &str, inline: bool) -> String {
    let text = if inline {
        text.trim_start_matches(|character: char| character.is_whitespace() && character != '\n')
    } else {
        text
    };
    let lines = lines(text.trim_end());
    let blank = |line: &Line<'_>| !line.kept && line.text.is_empty();
    let first = lines.iter().position(|line| !blank(line)).unwrap_or(0);
    let lines = &lines[first..];
    let common = lines
        .iter()
        .filter(|line| !line.kept && !blank(line))
        .map(|line| &line.text[..line.text.len() - line.text.trim_start().len()])
        .reduce(common_start)
        .unwrap_or("");
    let stored: Vec<&str> = lines
        .iter()
        .map(|line| match line.kept {
            true => line.text,
            false => line.text.strip_prefix(common).unwrap_or(line.text),
        })
        .collect();
    stored.join("\n")
}

/// The longest start `left` and `right` share.
fn common_start<'a>(left: &'a str, right: &str) -> &'a str {
    let shared = left
        .char_indices()
        .zip(right.chars())
        .find(|((_, a), b)| a != b)
        .map_or(left.len().min(right.len()), |((at, _), _)| at);
    &left[..shared]
}

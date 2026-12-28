//! The records of a seed's CSV, as RFC 4180 reads them, each with the line it starts on
//! (MG-REQ-0645.4).

use mergus_contracts::{Text, text};

/// One value of a CSV record: `None` for an empty value that is not quoted, which is NULL.
pub(crate) type Value = Option<String>;

/// One record of a CSV file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Record {
    /// The line of the file the record starts on, counted from 1.
    pub(crate) line: usize,
    /// Its values, in order.
    pub(crate) values: Vec<Value>,
}

/// The records of `text`, each a list of values separated by `delimiter`: a value in double
/// quotes may hold the delimiter, a line break and `""`, a quote. Empty lines are skipped.
///
/// # Errors
///
/// Fails with the line a quoted value starts on, and the reason, when it is never closed.
pub(crate) fn records(text: &str, delimiter: char) -> Result<Vec<Record>, (usize, Text)> {
    let mut read = Reader::default();
    let (mut line, mut in_quotes, mut opened) = (1, false, 1);
    let mut chars = text.chars().peekable();
    while let Some(next) = chars.next() {
        if next == '\n' {
            line += 1;
        }
        if in_quotes {
            in_quotes = quoted_char(next, &mut chars, &mut read.field);
            continue;
        }
        if !read.started {
            read.start = line;
        }
        match next {
            '"' if read.field.is_empty() && !read.quoted => {
                (in_quotes, read.quoted, read.started, opened) = (true, true, true, line);
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' => read.end_record(),
            other if other == delimiter => {
                read.end_value();
                read.started = true;
            }
            other => {
                read.field.push(other);
                read.started = true;
            }
        }
    }
    if in_quotes {
        return Err((opened, text!("load-quote-open")));
    }
    read.end_record();
    Ok(read.records)
}

/// The state of [`records`] between two characters outside quotes.
#[derive(Default)]
struct Reader {
    records: Vec<Record>,
    values: Vec<Value>,
    field: String,
    /// Whether the value being read was quoted.
    quoted: bool,
    /// Whether the record being read has a character.
    started: bool,
    /// The line the record being read starts on.
    start: usize,
}

impl Reader {
    /// Ends the value being read.
    fn end_value(&mut self) {
        let text = std::mem::take(&mut self.field);
        let quoted = std::mem::take(&mut self.quoted);
        self.values
            .push((quoted || !text.is_empty()).then_some(text));
    }

    /// Ends the record being read, unless the line is empty.
    fn end_record(&mut self) {
        if std::mem::take(&mut self.started) {
            self.end_value();
            let values = std::mem::take(&mut self.values);
            self.records.push(Record {
                line: self.start,
                values,
            });
        }
    }
}

/// Reads `next`, a character inside a quoted value, into `field`; `""` is one quote. Returns
/// whether the value is still open.
fn quoted_char(
    next: char,
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    field: &mut String,
) -> bool {
    match next {
        '"' if chars.peek() == Some(&'"') => {
            chars.next();
            field.push('"');
            true
        }
        '"' => false,
        other => {
            field.push(other);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Record, records};

    fn some(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    #[test]
    fn quoted_values_hold_delimiters_quotes_and_line_breaks() {
        let read = records("a;\"b;c\"\r\n\"say \"\"hi\"\"\";\"x\ny\"\n\n;\"\"\n", ';').unwrap();
        assert_eq!(
            read,
            [
                Record {
                    line: 1,
                    values: vec![some("a"), some("b;c")],
                },
                Record {
                    line: 2,
                    values: vec![some("say \"hi\""), some("x\ny")],
                },
                Record {
                    line: 5,
                    values: vec![None, some("")],
                },
            ]
        );
    }

    #[test]
    fn an_unclosed_quote_is_refused_with_its_line() {
        let refused = records("a,b\nc,\"d\n", ',').unwrap_err();
        assert_eq!(refused.0, 2);
    }

    #[test]
    fn a_last_line_without_a_line_break_is_a_record() {
        assert_eq!(records("a,b", ',').unwrap().len(), 1);
    }
}

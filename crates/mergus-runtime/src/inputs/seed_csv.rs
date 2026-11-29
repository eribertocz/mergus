//! The records of a seed's CSV, as RFC 4180 reads them, each with the line it starts on
//! (MG-REQ-0645.4).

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
pub(crate) fn records(text: &str, delimiter: char) -> Result<Vec<Record>, (usize, String)> {
    let mut records = Vec::new();
    let mut values = Vec::new();
    let mut field = String::new();
    let (mut quoted, mut in_quotes, mut started) = (false, false, false);
    let (mut line, mut start, mut opened) = (1, 1, 1);
    let mut chars = text.chars().peekable();
    while let Some(next) = chars.next() {
        if next == '\n' {
            line += 1;
        }
        if in_quotes {
            match next {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => in_quotes = false,
                other => field.push(other),
            }
            continue;
        }
        if !started {
            start = line;
        }
        match next {
            '"' if field.is_empty() && !quoted => {
                (in_quotes, quoted, started, opened) = (true, true, true, line);
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' => {
                if started {
                    values.push(value(&mut field, &mut quoted));
                    let values = std::mem::take(&mut values);
                    records.push(Record {
                        line: start,
                        values,
                    });
                }
                started = false;
            }
            other => {
                if other == delimiter {
                    values.push(value(&mut field, &mut quoted));
                } else {
                    field.push(other);
                }
                started = true;
            }
        }
    }
    if in_quotes {
        return Err((opened, "a quoted value is never closed".to_owned()));
    }
    if started {
        values.push(value(&mut field, &mut quoted));
        records.push(Record {
            line: start,
            values,
        });
    }
    Ok(records)
}

/// The value read into `field`, which is then empty again.
fn value(field: &mut String, quoted: &mut bool) -> Value {
    let text = std::mem::take(field);
    let was_quoted = std::mem::take(quoted);
    (was_quoted || !text.is_empty()).then_some(text)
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

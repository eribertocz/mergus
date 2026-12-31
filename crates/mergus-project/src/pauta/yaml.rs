//! The YAML of a declaration (`T001`): YAML 1.2 with the types of JSON and nothing else. Each
//! value keeps the line it is on, and a number the digits it is written with.

use mergus_contracts::{Text, text};
use saphyr_parser::{Event, Parser, ScalarStyle};
use serde_json::{Map, Number, Value};

/// The most values one inside another that a declaration may have.
const DEEPEST: usize = 100;

/// One value of a declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Node {
    /// The line it begins on, from 1.
    pub(crate) line: usize,
    /// What is written.
    pub(crate) written: Written,
}

/// What a value of a declaration is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Written {
    /// `null`, `~` or nothing.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number, as written.
    Number(String),
    /// Any other scalar, and every one in quotes.
    Text(String),
    /// A list.
    List(Vec<Node>),
    /// A mapping, in the order written.
    Map(Vec<Entry>),
}

/// One key of a mapping and its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    /// The key.
    pub(crate) key: String,
    /// The line of the key, from 1.
    pub(crate) line: usize,
    /// Its value.
    pub(crate) value: Node,
}

/// Why a text is not the YAML of a declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unread {
    /// The line, from 1.
    pub(crate) line: usize,
    /// What is wrong.
    pub(crate) why: Text,
}

impl Node {
    /// The value of the key `key`, when it is a mapping that has it.
    pub(crate) fn get(&self, key: &str) -> Option<&Node> {
        self.entries()
            .iter()
            .find(|entry| entry.key == key)
            .map(|entry| &entry.value)
    }

    /// Its keys, none when it is no mapping.
    pub(crate) fn entries(&self) -> &[Entry] {
        match &self.written {
            Written::Map(entries) => entries,
            _ => &[],
        }
    }

    /// Its items, none when it is no list.
    pub(crate) fn items(&self) -> &[Node] {
        match &self.written {
            Written::List(items) => items,
            _ => &[],
        }
    }

    /// Its text, when it is one.
    pub(crate) fn text(&self) -> Option<&str> {
        match &self.written {
            Written::Text(text) => Some(text),
            _ => None,
        }
    }

    /// Whether it is `true` or `false`, when it is one of them.
    pub(crate) fn bool(&self) -> Option<bool> {
        match &self.written {
            Written::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// The same value as JSON, for the schema: a number that JSON cannot hold is the largest one.
    pub(crate) fn to_json(&self) -> Value {
        match &self.written {
            Written::Null => Value::Null,
            Written::Bool(value) => Value::Bool(*value),
            Written::Number(written) => number(written),
            Written::Text(text) => Value::String(text.clone()),
            Written::List(items) => items.iter().map(Self::to_json).collect(),
            Written::Map(entries) => {
                let entries = entries.iter();
                let pairs = entries.map(|entry| (entry.key.clone(), entry.value.to_json()));
                Value::Object(pairs.collect::<Map<_, _>>())
            }
        }
    }
}

/// The JSON number of the text `written`.
fn number(written: &str) -> Value {
    let plain = written.strip_prefix('+').unwrap_or(written);
    if let Ok(whole) = plain.parse::<i64>() {
        return Value::from(whole);
    }
    if let Ok(whole) = plain.parse::<u64>() {
        return Value::from(whole);
    }
    let value: f64 = plain.parse().unwrap_or(f64::MAX);
    let value = value.clamp(f64::MIN, f64::MAX);
    Number::from_f64(value).map_or(Value::Null, Value::Number)
}

/// Reads `bytes`, the text of a declaration.
///
/// # Errors
///
/// Fails when it is not UTF-8, not YAML 1.2, or has an anchor, a tag, a repeated key, a key that
/// is not text or a second document.
pub(crate) fn read(bytes: &[u8]) -> Result<Node, Unread> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Err(unread(1, text!("project-pauta-not-utf8")));
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut reader = Reader::default();
    for event in Parser::new_from_str(text) {
        let (event, span) = event.map_err(|error| {
            let why = Text::verbatim(error.info());
            unread(error.marker().line().max(1), why)
        })?;
        reader.event(event, span.start.line().max(1))?;
    }
    Ok(reader.root.unwrap_or(Node {
        line: 1,
        written: Written::Null,
    }))
}

fn unread(line: usize, why: Text) -> Unread {
    Unread { line, why }
}

/// A list or a mapping whose end was not read yet.
struct Open {
    line: usize,
    written: Written,
    /// The key of a mapping whose value comes next, with its line.
    key: Option<(String, usize)>,
}

/// The values read so far.
#[derive(Default)]
struct Reader {
    open: Vec<Open>,
    root: Option<Node>,
}

impl Reader {
    /// Takes the next event, at `line`.
    fn event(&mut self, event: Event<'_>, line: usize) -> Result<(), Unread> {
        match event {
            Event::Alias(_) => Err(unread(line, text!("project-pauta-anchor"))),
            Event::Scalar(_, _, anchor, _)
            | Event::SequenceStart(anchor, _)
            | Event::MappingStart(anchor, _)
                if anchor > 0 =>
            {
                Err(unread(line, text!("project-pauta-anchor")))
            }
            Event::Scalar(_, _, _, Some(_))
            | Event::SequenceStart(_, Some(_))
            | Event::MappingStart(_, Some(_)) => Err(unread(line, text!("project-pauta-tag"))),
            Event::Scalar(text, style, _, None) => {
                let written = if style == ScalarStyle::Plain {
                    plain(&text)
                } else {
                    Written::Text(text.into_owned())
                };
                self.value(Node { line, written })
            }
            Event::SequenceStart(_, None) => self.begin(line, Written::List(Vec::new())),
            Event::MappingStart(_, None) => self.begin(line, Written::Map(Vec::new())),
            Event::SequenceEnd | Event::MappingEnd => match self.open.pop() {
                Some(Open { line, written, .. }) => self.value(Node { line, written }),
                None => Ok(()),
            },
            Event::DocumentStart(_) if self.root.is_some() => {
                Err(unread(line, text!("project-pauta-documents")))
            }
            _ => Ok(()),
        }
    }

    /// Opens a list or a mapping.
    fn begin(&mut self, line: usize, written: Written) -> Result<(), Unread> {
        let is_key = matches!(
            self.open.last(),
            Some(Open {
                written: Written::Map(_),
                key: None,
                ..
            })
        );
        if is_key {
            return Err(unread(line, text!("project-pauta-key-not-text")));
        }
        if self.open.len() >= DEEPEST {
            return Err(unread(line, text!("project-pauta-too-deep")));
        }
        self.open.push(Open {
            line,
            written,
            key: None,
        });
        Ok(())
    }

    /// Puts `node` where it was written: an item, a key, a value or the whole document.
    fn value(&mut self, node: Node) -> Result<(), Unread> {
        let Some(open) = self.open.last_mut() else {
            self.root = Some(node);
            return Ok(());
        };
        match &mut open.written {
            Written::List(items) => items.push(node),
            Written::Map(entries) => match open.key.take() {
                Some((key, line)) => entries.push(Entry {
                    key,
                    line,
                    value: node,
                }),
                None => {
                    let Written::Text(key) = node.written else {
                        return Err(unread(node.line, text!("project-pauta-key-not-text")));
                    };
                    if entries.iter().any(|entry| entry.key == key) {
                        let why = text!("project-pauta-key-repeated", key);
                        return Err(unread(node.line, why));
                    }
                    open.key = Some((key, node.line));
                }
            },
            _ => {}
        }
        Ok(())
    }
}

/// What a scalar without quotes is, by the core schema of YAML 1.2 with the types of JSON: `no`,
/// `yes`, `on` and a date are text.
fn plain(text: &str) -> Written {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => Written::Null,
        "true" | "True" | "TRUE" => Written::Bool(true),
        "false" | "False" | "FALSE" => Written::Bool(false),
        _ if is_number(text) => Written::Number(text.to_owned()),
        _ => Written::Text(text.to_owned()),
    }
}

/// Whether `text` is `[-+]?(\.[0-9]+|[0-9]+(\.[0-9]*)?)([eE][-+]?[0-9]+)?`.
fn is_number(text: &str) -> bool {
    let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
    let (mantissa, exponent) = match unsigned.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (unsigned, None),
    };
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let whole = match mantissa.split_once('.') {
        Some(("", fraction)) => digits(fraction),
        Some((whole, fraction)) => digits(whole) && (fraction.is_empty() || digits(fraction)),
        None => digits(mantissa),
    };
    let power = exponent
        .is_none_or(|exponent| digits(exponent.strip_prefix(['-', '+']).unwrap_or(exponent)));
    whole && power
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::read;

    fn line_of(text: &str) -> usize {
        read(text.as_bytes()).unwrap_err().line
    }

    #[test]
    fn mg_req_0600_a_declaration_is_yaml_with_the_types_of_json() {
        let text = "a: no\nb: 2026-01-05\nc: [1, -2.50, 1e3, .5, x.5, x., 1.x, 1ex]\nd: ~\ne: \"1\"\non: true\nf:\n";
        let node = read(text.as_bytes()).unwrap();
        let expected = json!({
            "a": "no", "b": "2026-01-05", "c": [1, -2.5, 1000.0, 0.5, "x.5", "x.", "1.x", "1ex"], "d": null, "e": "1",
            "on": true, "f": null,
        });
        assert_eq!(node.to_json(), expected);
        assert_eq!(node.get("c").unwrap().line, 3);
        assert_eq!(read(b"").unwrap().to_json(), json!(null));
        assert_eq!(
            read("\u{feff}a: 1".as_bytes()).unwrap().to_json(),
            json!({ "a": 1 })
        );
    }

    #[test]
    fn mg_req_0600_what_json_has_not_is_refused_with_its_line() {
        assert_eq!(line_of("a: 1\na: 2\n"), 2);
        assert_eq!(line_of("a: &x 1\n"), 1);
        assert_eq!(line_of("a: 1\nb: !!str 1\n"), 2);
        assert_eq!(line_of("a: 1\n2: b\n"), 2);
        assert_eq!(line_of("? [a]\n: b\n"), 1);
        assert_eq!(line_of("a: 1\n---\nb: 1\n"), 2);
        assert_eq!(read(b"a: \xff").unwrap_err().line, 1);
        assert_eq!(line_of(&"[".repeat(200)), 1);
    }
}

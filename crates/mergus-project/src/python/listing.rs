//! The steps of a `.py` model as its file writes them (MG-REQ-0671.2): the text and the title
//! of each public function, cut from the file without changing a byte.

use std::ops::Range;

use mergus_ports::Python;

use super::{parse, stem, steps_of, to_usize};
use crate::{LayoutError, ModelLanguage, StepHeader, WrittenStep};

/// Returns the steps of the `.py` model at `path` holding `bytes`, read through `python`: its
/// public functions in the order written, the one that is the result last (MG-REQ-0671.2). The
/// text of a step is its function, with its decorators.
///
/// # Errors
///
/// Fails with [`LayoutError::Invalid`] carrying the syntax error of a file that is not valid
/// Python, and with [`LayoutError::Port`] when `python` fails otherwise.
pub fn read_python_steps(
    path: &str,
    bytes: &[u8],
    python: &dyn Python,
) -> Result<Vec<WrittenStep>, LayoutError> {
    let tree = parse(path, bytes, python)?;
    let text = String::from_utf8_lossy(bytes);
    let lines: Vec<&str> = text.lines().collect();
    let starts = top_level(&lines);
    let mut steps: Vec<WrittenStep> = steps_of(path, &tree, &mut Vec::new())
        .into_iter()
        .map(|function| {
            let place = place(&lines, &starts, to_usize(function.line).saturating_sub(1));
            WrittenStep {
                name: function.name.clone(),
                language: ModelLanguage::Python,
                title: title(&lines[..place.start]),
                text: lines[place].join("\n"),
                header: StepHeader::default(),
            }
        })
        .collect();
    let result = stem(path);
    // A stable sort: the other functions keep the order of the file.
    steps.sort_by_key(|step| step.name == result);
    Ok(steps)
}

/// The lines of the function whose `def` is at the index `def` of `lines`, from its first
/// decorator to its last line of code. `starts` are the lines a top-level statement starts at.
fn place(lines: &[&str], starts: &[usize], def: usize) -> Range<usize> {
    let own = starts.partition_point(|start| *start < def);
    let decorators = starts[..own]
        .iter()
        .rev()
        .take_while(|start| lines[**start].starts_with('@'))
        .last();
    let start = decorators.copied().unwrap_or(def).min(lines.len());
    let next = starts.iter().find(|start| **start > def);
    let limit = next.copied().unwrap_or(lines.len());
    let is_code = |line: &&str| !line.trim().is_empty() && !line.starts_with('#');
    let length = lines[start..limit].iter().rposition(is_code);
    start..start + length.map_or(0, |last| last + 1)
}

/// The title of a step whose text starts after the last of `before`: the comment lines
/// directly before it, without their marker (MG-REQ-0671.5).
fn title(before: &[&str]) -> Option<String> {
    let count = before
        .iter()
        .rev()
        .take_while(|line| line.starts_with('#'))
        .count();
    let block = &before[before.len() - count..];
    (count > 0).then(|| {
        let line = |line: &&str| {
            let text = line.strip_prefix('#').unwrap_or(line);
            text.strip_prefix(' ').unwrap_or(text).trim_end().to_owned()
        };
        block.iter().map(line).collect::<Vec<_>>().join("\n")
    })
}

/// The indexes of `lines` where a statement of the top level starts: a line that is not
/// indented, not a comment and not inside a string, a bracket or a continued line.
fn top_level(lines: &[&str]) -> Vec<usize> {
    let mut state = State::default();
    let mut starts = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let inside = state.quote.is_some() || state.depth > 0 || state.continued;
        let first = line.chars().next();
        if !inside && first.is_some_and(|first| !first.is_whitespace() && first != '#') {
            starts.push(index);
        }
        state.line(line);
    }
    starts
}

/// What the end of a line leaves open.
#[derive(Default)]
struct State {
    /// The quotes that close the open string.
    quote: Option<&'static str>,
    /// The brackets open.
    depth: usize,
    /// Whether the line ends with `\`.
    continued: bool,
}

impl State {
    fn line(&mut self, line: &str) {
        self.continued = false;
        let mut rest = line;
        while let Some(first) = rest.chars().next() {
            let mut length = first.len_utf8();
            if first == '\\' {
                let next = rest[length..].chars().next();
                self.continued = next.is_none();
                length += next.map_or(0, char::len_utf8);
            } else if let Some(quote) = self.quote {
                if rest.starts_with(quote) {
                    self.quote = None;
                    length = quote.len();
                }
            } else if first == '#' {
                break;
            } else if let Some(quote) = ["\"\"\"", "'''", "\"", "'"]
                .into_iter()
                .find(|quote| rest.starts_with(quote))
            {
                self.quote = Some(quote);
                length = quote.len();
            } else if matches!(first, '(' | '[' | '{') {
                self.depth += 1;
            } else if matches!(first, ')' | ']' | '}') {
                self.depth = self.depth.saturating_sub(1);
            }
            rest = &rest[length..];
        }
    }
}

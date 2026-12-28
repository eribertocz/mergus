//! The hash chain of the audit log (MG-REQ-1054.2, MG-REQ-1054.4): each line names the
//! SHA-256 of the line before it, and its `sequence` counts from 1.

use mergus_contracts::{Text, text};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The prefix of a hash of the chain.
const PREFIX: &str = "sha256:";

/// The `previous` of the first line: `sha256:` and 64 zeros (MG-REQ-1054.2).
pub const FIRST_PREVIOUS: &str =
    "sha256:0000000000000000000000000000000000000000000000000000000000000000";

/// The member that holds the hash of the line before.
pub const PREVIOUS: &str = "previous";

/// The member that counts the lines from 1.
pub const SEQUENCE: &str = "sequence";

/// The `previous` of the line after `line`: `sha256:` and the 64 lowercase hexadecimal digits
/// of the SHA-256 of its bytes, without its line feed (MG-REQ-1054.2).
#[must_use]
pub fn line_hash(line: &str) -> String {
    let digest = Sha256::digest(line.as_bytes());
    let mut hash = String::with_capacity(PREFIX.len() + 64);
    hash.push_str(PREFIX);
    for byte in digest {
        hash.push_str(&format!("{byte:02x}"));
    }
    hash
}

/// The `sequence` and `previous` of the line that follows the last line of `log`, the text of
/// an audit log: `1` and [`FIRST_PREVIOUS`] for an empty one. Last lines that are not entries
/// each count one more than the line before.
#[must_use]
pub fn next_link(log: &str) -> (u64, String) {
    last_link(log).unwrap_or_else(|| {
        let lines = lines(log);
        let count = u64::try_from(lines.len()).unwrap_or(u64::MAX);
        let previous = lines.last().map(|last| line_hash(last));
        let previous = previous.unwrap_or_else(|| FIRST_PREVIOUS.to_owned());
        (count.saturating_add(1), previous)
    })
}

/// [`next_link`] of a log that ends with `tail`, some of its last whole lines; `None` when
/// none of them has a `sequence` to count from, so that more lines are needed
/// (MG-REQ-1355.3).
#[must_use]
pub fn last_link(tail: &str) -> Option<(u64, String)> {
    let lines = lines(tail);
    let last = lines.last()?;
    let (after, sequence) = (1..)
        .zip(lines.iter().rev())
        .find_map(|(after, line)| Some((after, parse(line)?.0?)))?;
    Some((sequence.saturating_add(after), line_hash(last)))
}

/// Whether `line`, the end of a log after its last line feed, is a whole line: a JSON object.
/// A write that was cut leaves only the start of one, which is none.
#[must_use]
pub fn is_whole_line(line: &str) -> bool {
    parse(line).is_some()
}

/// A line of the audit log that breaks the chain (MG-REQ-1054.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditFinding {
    /// The line, from 1.
    pub line: usize,
    /// What is wrong with it.
    pub reason: Text,
}

/// What [`verify_audit`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditCheck {
    /// How many lines the log holds.
    pub entries: usize,
    /// Every line that breaks the chain, in order.
    pub findings: Vec<AuditFinding>,
}

/// Walks every line of `log`, the text of an audit log, and finds each one that is not valid
/// JSON or whose `sequence` or `previous` does not follow the line before it: an edit,
/// deletion or reordering of that line (MG-REQ-1054.4). An empty log is an empty chain.
#[must_use]
pub fn verify_audit(log: &str) -> AuditCheck {
    let mut check = AuditCheck::default();
    let mut expected = (1, FIRST_PREVIOUS.to_owned());
    for (index, line) in lines(log).into_iter().enumerate() {
        let number = index + 1;
        check.entries = number;
        let fallback = u64::try_from(number).unwrap_or(u64::MAX);
        let next_sequence = match parse(line) {
            None => {
                check.findings.push(AuditFinding {
                    line: number,
                    reason: text!("security-audit-not-json"),
                });
                fallback
            }
            Some((sequence, previous)) => {
                if let Some(reason) = broken(sequence, previous.as_deref(), &expected) {
                    check.findings.push(AuditFinding {
                        line: number,
                        reason,
                    });
                }
                sequence.unwrap_or(fallback)
            }
        };
        expected = (next_sequence.saturating_add(1), line_hash(line));
    }
    check
}

/// Why a line with `sequence` and `previous` does not follow the line before, which calls
/// for `expected`; `None` when it does.
fn broken(sequence: Option<u64>, previous: Option<&str>, expected: &(u64, String)) -> Option<Text> {
    let (expected_sequence, expected_previous) = expected;
    if sequence != Some(*expected_sequence) {
        let broken = match sequence {
            None => text!("security-audit-no-number"),
            Some(found) => text!("security-audit-number", found),
        };
        return Some(
            broken
                .with("sequence", SEQUENCE)
                .with("expected_sequence", expected_sequence),
        );
    }
    if previous != Some(expected_previous.as_str()) {
        return Some(text!("security-audit-hash", previous = PREVIOUS));
    }
    None
}

/// The `sequence` and `previous` of `line`, `None` when it is not a JSON object.
fn parse(line: &str) -> Option<(Option<u64>, Option<String>)> {
    let Ok(Value::Object(entry)) = serde_json::from_str::<Value>(line) else {
        return None;
    };
    let sequence = entry.get(SEQUENCE).and_then(Value::as_u64);
    let previous = entry
        .get(PREVIOUS)
        .and_then(Value::as_str)
        .map(str::to_owned);
    Some((sequence, previous))
}

/// The lines of `log`, without their line feeds; the empty text after a last line feed is no
/// line.
fn lines(log: &str) -> Vec<&str> {
    if log.is_empty() {
        return Vec::new();
    }
    log.strip_suffix('\n').unwrap_or(log).split('\n').collect()
}

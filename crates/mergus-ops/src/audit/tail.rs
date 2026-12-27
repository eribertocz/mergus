//! The end of the audit log, read without the lines before it (MG-REQ-1355.3).

use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use mergus_ports::{FileSystem, Operation, Place, PortError, PortName, SeekRead, message};
use mergus_security::{is_whole_line, last_link, next_link};

/// How many bytes the end of the log is read by: about the size of a few entries.
const BLOCK: u64 = 1_024;

/// Where the next line of the log goes, and what it follows.
pub(super) struct End {
    /// The bytes of the log up to the end of its last whole line.
    pub(super) length: u64,
    /// Whether those bytes end with a line feed, or are none.
    pub(super) fed: bool,
    /// The `sequence` and `previous` of the next line (MG-REQ-1054.2).
    pub(super) next: (u64, String),
}

/// Reads the end of the log at `path`, block by block from its last byte, until it holds a
/// line whose `sequence` the next one counts from. Only a log whose last lines are no entries,
/// which no append leaves, makes it read further. A log that is missing is empty.
///
/// # Errors
///
/// Fails with a [`PortError`] of its kind when the log cannot be read.
pub(super) fn end(files: &dyn FileSystem, path: &Path) -> Result<End, PortError> {
    let mut log = match files.open(path) {
        Ok(log) => log,
        Err(PortError::NotFound(_)) => {
            return Ok(End {
                length: 0,
                fed: true,
                next: next_link(""),
            });
        }
        Err(error) => return Err(error),
    };
    let read = |error: io::Error| {
        Place::new(
            PortName::FileSystem,
            Operation::Read,
            path.display().to_string(),
        )
        .io(&error)
    };
    let mut start = log.seek(SeekFrom::End(0)).map_err(read)?;
    let mut tail = Vec::new();
    loop {
        let block = start.min(BLOCK);
        start = start.saturating_sub(block);
        let mut bytes = read_at(log.as_mut(), start, block).map_err(read)?;
        bytes.append(&mut tail);
        tail = bytes;
        if let Some(end) = end_of(&tail, start) {
            return Ok(end);
        }
        if start == 0 {
            let place = Place::new(
                PortName::FileSystem,
                Operation::Read,
                path.display().to_string(),
            );
            return Err(place.failed(message!("ops-too-large")));
        }
    }
}

/// The `length` bytes of `log` from `start`.
fn read_at(log: &mut dyn SeekRead, start: u64, length: u64) -> io::Result<Vec<u8>> {
    log.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    log.take(length).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The end of a log whose bytes from `start` are `tail`; `None` when the lines before `start`
/// are needed too. The bytes after the last line feed are a line when they are whole, and what
/// a cut write left when they are not.
fn end_of(tail: &[u8], start: u64) -> Option<End> {
    // A line is whole in `tail` only after a line feed, or at the start of the log.
    let first = match start {
        0 => 0,
        _ => tail
            .iter()
            .position(|byte| *byte == b'\n')?
            .checked_add(1)?,
    };
    let lines = tail.get(first..)?;
    let after = match lines.iter().rposition(|byte| *byte == b'\n') {
        Some(feed) => feed.checked_add(1)?,
        None => 0,
    };
    let (whole, rest) = lines.split_at_checked(after)?;
    let kept = match rest.is_empty() || !is_whole_line(&String::from_utf8_lossy(rest)) {
        true => whole,
        false => lines,
    };
    let text = String::from_utf8_lossy(kept);
    let next = match start {
        0 => next_link(&text),
        _ => last_link(&text)?,
    };
    let held = first.checked_add(kept.len())?;
    Some(End {
        length: start.checked_add(u64::try_from(held).ok()?)?,
        fed: kept.last().is_none_or(|byte| *byte == b'\n'),
        next,
    })
}

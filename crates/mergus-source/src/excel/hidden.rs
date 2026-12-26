//! The hidden rows and columns of a sheet, and the rows a filter hides, which `calamine` does
//! not give (MG-REQ-0461.7). They are read all the same; the report only says that there are
//! some, so this looks for the marks and nothing else.

use std::io::{BufRead, BufReader, Error, ErrorKind, Read, Result, Seek};

/// The first and last rows, or columns, of each hidden run, from 0.
type Runs = Vec<(u32, u32)>;

/// What is hidden in a sheet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Hidden {
    /// The runs of hidden rows, in order.
    pub(super) rows: Runs,
    /// The runs of hidden columns.
    pub(super) columns: Runs,
}

impl Hidden {
    /// Adds the hidden row `row`.
    fn row(&mut self, row: u32) {
        match self.rows.last_mut() {
            Some((_, last)) if last.checked_add(1) == Some(row) => *last = row,
            _ => self.rows.push((row, row)),
        }
    }
}

/// Whether one of `runs` holds `place`.
pub(super) fn holds(runs: &Runs, place: u32) -> bool {
    let after = runs.partition_point(|(first, _)| *first <= place);
    after > 0 && runs[after - 1].1 >= place
}

/// The file is not where a workbook has its parts.
fn elsewhere() -> Error {
    Error::from(ErrorKind::InvalidData)
}

/// The hidden rows and columns of the sheet at `place` of the `.xlsx` of `file`.
pub(super) fn xlsx_hidden(file: impl Read + Seek, place: usize) -> Result<Hidden> {
    let mut parts = zip::ZipArchive::new(file)?;
    let mut ids = Vec::new();
    tags(part(&mut parts, "xl/workbook.xml")?, |name, attributes| {
        if name == "sheet" {
            ids.push(attribute(attributes, "id").map(str::to_owned));
        }
    })?;
    let id = ids.into_iter().nth(place).flatten().ok_or_else(elsewhere)?;
    let sheet = target(&mut parts, "xl/_rels/workbook.xml.rels", &id)?;
    let mut hidden = Hidden::default();
    let mut next = 0_u32;
    tags(part(&mut parts, &sheet)?, |name, attributes| {
        let number = |key| attribute(attributes, key).and_then(|text| text.parse::<u32>().ok());
        let marked = matches!(attribute(attributes, "hidden"), Some("1" | "true"));
        match name {
            "row" => {
                let row = number("r").map_or(next, |row| row.saturating_sub(1));
                next = row.saturating_add(1);
                if marked {
                    hidden.row(row);
                }
            }
            "col" if marked => {
                if let (Some(first), Some(last)) = (number("min"), number("max")) {
                    let run = (first.saturating_sub(1), last.saturating_sub(1));
                    hidden.columns.push(run);
                }
            }
            _ => {}
        }
    })?;
    Ok(hidden)
}

/// The hidden rows and columns of the sheet at `place` of the `.xlsb` of `file`.
pub(super) fn xlsb_hidden(file: impl Read + Seek, place: usize) -> Result<Hidden> {
    /// The records `BrtBundleSh`, `BrtRowHdr` and `BrtColInfo`.
    const SHEET: u32 = 156;
    const ROW: u32 = 0;
    const COLUMN: u32 = 60;
    let mut parts = zip::ZipArchive::new(file)?;
    let mut ids = Vec::new();
    records(part(&mut parts, "xl/workbook.bin")?, |kind, data| {
        if kind == SHEET {
            // Its state and number, then the id of its part: a length and UTF-16.
            let length = u32_at(data, 8).and_then(|length| usize::try_from(length).ok());
            let text = length.and_then(|length| data.get(12..12_usize.checked_add(length * 2)?));
            ids.push(text.map(utf16));
        }
    })?;
    let id = ids.into_iter().nth(place).flatten().ok_or_else(elsewhere)?;
    let sheet = target(&mut parts, "xl/_rels/workbook.bin.rels", &id)?;
    let mut hidden = Hidden::default();
    records(part(&mut parts, &sheet)?, |kind, data| match kind {
        ROW if data.get(11).is_some_and(|flags| flags & 0x10 != 0) => {
            if let Some(row) = u32_at(data, 0) {
                hidden.row(row);
            }
        }
        COLUMN if data.get(16).is_some_and(|flags| flags & 1 != 0) => {
            hidden.columns.extend(u32_at(data, 0).zip(u32_at(data, 4)));
        }
        _ => {}
    })?;
    Ok(hidden)
}

/// The record `EOF` of an `.xls`.
const END: u16 = 0x000A;

/// The hidden rows and columns of the sheet at `place` of the `.xls` of `file`.
pub(super) fn xls_hidden(file: impl Read + Seek, place: usize) -> Result<Hidden> {
    /// The records `Row`, `ColInfo`, `BOF` and `EOF`.
    const ROW: u16 = 0x0208;
    const COLUMN: u16 = 0x007D;
    const START: u16 = 0x0809;
    let mut parts = cfb::CompoundFile::open(file)?;
    let mut book = Vec::new();
    let name = if parts.exists("Workbook") {
        "Workbook"
    } else {
        "Book"
    };
    parts.open_stream(name)?.read_to_end(&mut book)?;
    let u16_at = |data: &[u8], at: usize| {
        let bytes = data.get(at..at + 2)?;
        Some(u16::from_le_bytes([bytes[0], bytes[1]]))
    };
    let record = |at: usize| {
        let (kind, length) = (u16_at(&book, at)?, usize::from(u16_at(&book, at + 2)?));
        Some((kind, book.get(at + 4..at + 4 + length)?))
    };
    let mut at = start_of(&record, place).ok_or_else(elsewhere)?;
    let mut hidden = Hidden::default();
    // A chart inside the sheet has its own `BOF` and `EOF`.
    let mut depth = 0_usize;
    while let Some((kind, data)) = record(at) {
        match kind {
            START => depth += 1,
            END if depth <= 1 => return Ok(hidden),
            END => depth -= 1,
            ROW if u16_at(data, 12).is_some_and(|flags| flags & 0x20 != 0) => {
                if let Some(row) = u16_at(data, 0) {
                    hidden.row(row.into());
                }
            }
            COLUMN if u16_at(data, 8).is_some_and(|flags| flags & 1 != 0) => {
                let run = u16_at(data, 0).zip(u16_at(data, 2));
                hidden
                    .columns
                    .extend(run.map(|(a, b)| (a.into(), b.into())));
            }
            _ => {}
        }
        at += 4 + data.len();
    }
    Err(elsewhere())
}

/// Where the sheet at `place` of an `.xls` starts, as its first records say. `record` gives the
/// kind and the content of the record at a position.
fn start_of<'a>(record: &dyn Fn(usize) -> Option<(u16, &'a [u8])>, place: usize) -> Option<usize> {
    /// The record `BoundSheet8`.
    const SHEET: u16 = 0x0085;
    let (mut at, mut starts) = (0, Vec::new());
    while let Some((kind, data)) = record(at).filter(|(kind, _)| *kind != END) {
        if kind == SHEET {
            starts.push(u32_at(data, 0));
        }
        at += 4 + data.len();
    }
    usize::try_from(starts.into_iter().nth(place).flatten()?).ok()
}

/// The part `name` of `parts`, whatever its letter case.
fn part<'a, R: Read + Seek>(
    parts: &'a mut zip::ZipArchive<R>,
    name: &str,
) -> Result<BufReader<impl Read + 'a>> {
    let found = parts
        .file_names()
        .flatten()
        .find(|part| part.eq_ignore_ascii_case(name))
        .map(std::borrow::Cow::into_owned)
        .ok_or_else(elsewhere)?;
    Ok(BufReader::with_capacity(1 << 16, parts.by_name(&found)?))
}

/// The part that `id` names in the relationships `rels` of the workbook.
fn target<R: Read + Seek>(parts: &mut zip::ZipArchive<R>, rels: &str, id: &str) -> Result<String> {
    let mut found = None;
    tags(part(parts, rels)?, |name, attributes| {
        if name == "Relationship" && attribute(attributes, "Id") == Some(id) {
            found = attribute(attributes, "Target").map(str::to_owned);
        }
    })?;
    let found = found.ok_or_else(elsewhere)?;
    Ok(match found.strip_prefix('/') {
        Some(whole) => whole.to_owned(),
        None => format!("xl/{found}"),
    })
}

/// Calls `each` with the name, without its prefix, and the attributes of each opening tag of
/// the XML of `reader`.
fn tags(mut reader: impl BufRead, mut each: impl FnMut(&str, &str)) -> Result<()> {
    let mut tag = Vec::new();
    while reader.skip_until(b'<')? > 0 {
        tag.clear();
        // A `>` inside a quoted value does not end the tag.
        while reader.read_until(b'>', &mut tag)? > 0
            && tag.iter().filter(|byte| **byte == b'"').count() % 2 == 1
        {}
        let Ok(text) = std::str::from_utf8(&tag) else {
            continue;
        };
        if text.starts_with(['/', '!', '?']) {
            continue;
        }
        let end = text.find([' ', '\t', '\r', '\n', '/', '>']).unwrap_or(0);
        let (name, attributes) = text.split_at(end);
        each(name.rsplit(':').next().unwrap_or(name), attributes);
    }
    Ok(())
}

/// The value of `key`, with any prefix, among the `attributes` of a tag.
fn attribute<'a>(attributes: &'a str, key: &str) -> Option<&'a str> {
    let mut rest = attributes;
    while let Some((name, after)) = rest.split_once('=') {
        let after = after.trim_start();
        let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, next) = after[1..].split_once(quote)?;
        if name.trim().rsplit(':').next() == Some(key) {
            return Some(value);
        }
        rest = next;
    }
    None
}

/// Calls `each` with the kind and the data of each record of the binary part of `reader`.
fn records(mut reader: impl Read, mut each: impl FnMut(u32, &[u8])) -> Result<()> {
    let mut data = Vec::new();
    while let Some(kind) = number(&mut reader, 2)? {
        let length = number(&mut reader, 4)?.ok_or_else(elsewhere)?;
        data.clear();
        let read = reader.by_ref().take(length.into()).read_to_end(&mut data)?;
        if u32::try_from(read) != Ok(length) {
            return Err(elsewhere());
        }
        each(kind, &data);
    }
    Ok(())
}

/// The number at the start of `reader`, seven bits a byte and at most `most` bytes; `None` at
/// its end.
fn number(reader: &mut impl Read, most: u32) -> Result<Option<u32>> {
    let mut value = 0_u32;
    for index in 0..most {
        let mut byte = [0_u8];
        if reader.read(&mut byte)? == 0 {
            return if index == 0 {
                Ok(None)
            } else {
                Err(elsewhere())
            };
        }
        value |= u32::from(byte[0] & 0x7F) << (7 * index);
        if byte[0] & 0x80 == 0 {
            break;
        }
    }
    Ok(Some(value))
}

/// The little-endian number at `at` of `data`.
fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at + 4)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// The text of little-endian UTF-16 `bytes`.
fn utf16(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    use super::{attribute, holds, records, tags};

    #[test]
    fn the_tags_of_a_sheet_are_found() {
        let xml = br#"<?xml version="1.0"?><x:row r="2" note="a>b" hidden="1"><c><v>1</v></c>
            </x:row><!-- <row r="9"/> --><row r="3"/><col min='1' max="2" hidden="true"/>"#;
        let mut found = Vec::new();
        tags(xml.as_slice(), |name, attributes| {
            let hidden = attribute(attributes, "hidden").map(str::to_owned);
            found.push((
                name.to_owned(),
                attribute(attributes, "r").map(str::to_owned),
                hidden,
            ));
        })
        .unwrap();
        let rows: Vec<_> = found
            .iter()
            .filter(|(name, ..)| name != "c" && name != "v")
            .collect();
        assert_eq!(
            rows[0],
            &("row".to_owned(), Some("2".to_owned()), Some("1".to_owned()))
        );
        assert_eq!(rows.last().unwrap().2.as_deref(), Some("true"));
    }

    #[test]
    fn the_records_of_a_binary_part_are_read() {
        let mut kinds = Vec::new();
        let bytes = [0x9C, 0x01, 0x02, 7, 8, 0x3C, 0x00];
        records(bytes.as_slice(), |kind, data| {
            kinds.push((kind, data.to_vec()))
        })
        .unwrap();
        assert_eq!(kinds, [(156, vec![7, 8]), (60, vec![])]);
        assert!(records([0x01_u8, 0x05, 1].as_slice(), |_, _| ()).is_err());
    }

    #[test]
    fn a_run_holds_its_ends() {
        let runs = vec![(2, 4), (9, 9)];
        let held: Vec<u32> = (0..12).filter(|place| holds(&runs, *place)).collect();
        assert_eq!(held, [2, 3, 4, 9]);
    }
}

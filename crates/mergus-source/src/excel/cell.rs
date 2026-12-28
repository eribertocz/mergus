//! One cell of a workbook: its value as the workbook stores it, never as a number format shows
//! it (MG-REQ-0461.7), and the name Excel gives it.

use mergus_contracts::time::{clock_text, date_text, days_from_civil};
use mergus_contracts::{Text, Told, displayed, text};

use crate::temporal::Temporal;

/// Milliseconds in a day.
const DAY_MILLIS: i64 = 86_400_000;

/// Microseconds in a day.
pub(crate) const DAY_MICROS: i64 = 86_400_000_000;

/// The last serial of the 1900 system, 9999-12-31.
const LAST_SERIAL: i64 = 2_958_465;

/// Whole numbers from here on have more than the 15 digits Excel keeps (MG-REQ-0461.3).
pub(crate) const ROUNDED: f64 = 1e15;

/// What a cell holds.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    /// Nothing, or a text without a character.
    Empty,
    /// A text.
    Text(String),
    /// A number.
    Number(f64),
    /// `TRUE` or `FALSE`.
    Bool(bool),
    /// A date without time of day, in days since 1970-01-01.
    Day(i64),
    /// A date with a time of day, in microseconds since 1970-01-01.
    Instant(i64),
    /// A time of day, in microseconds since midnight.
    Time(i64),
    /// An error, such as `#N/A`.
    Error(String),
    /// A formula with no stored value (MG-REQ-0461.6).
    Uncomputed,
}

impl Value {
    /// The value of the text `text`.
    pub(crate) fn text(text: String) -> Self {
        if text.is_empty() {
            Self::Empty
        } else {
            Self::Text(text)
        }
    }

    /// The date, time or both of the serial number `serial`, in the 1904 system when `since_1904`
    /// (MG-REQ-0461.7). A duration of a day or more, and a serial that names no date, such as the
    /// 29 February 1900 that Excel counts, are given as text: no type holds them.
    pub(crate) fn serial(serial: f64, duration: bool, since_1904: bool) -> Self {
        let last = if since_1904 {
            LAST_SERIAL - 1_462
        } else {
            LAST_SERIAL
        };
        // The comparison is false for NaN.
        if !(0.0..(last + 1) as f64).contains(&serial) {
            return Self::Text(number_text(serial));
        }
        // Excel keeps milliseconds; the value is in range, so the product is exact enough.
        let millis = (serial * DAY_MILLIS as f64).round() as i64;
        let (day, time) = (millis.div_euclid(DAY_MILLIS), millis.rem_euclid(DAY_MILLIS));
        if day == 0 {
            return Self::Time(time * 1_000);
        }
        if duration {
            let seconds = millis / 1_000;
            return Self::Text(clock_text(seconds));
        }
        let epoch = match (since_1904, day) {
            (true, _) => days_from_civil(1904, 1, 1),
            (false, 1..=59) => days_from_civil(1899, 12, 31),
            (false, 60) => return Self::Text("1900-02-29".to_owned()),
            (false, _) => days_from_civil(1899, 12, 30),
        };
        Self::moment(epoch + day, time * 1_000)
    }

    /// The date or time of `text`, ISO 8601, as a strict workbook stores it; the text itself
    /// when it is none.
    pub(crate) fn iso(text: &str) -> Self {
        let trimmed = text.trim().trim_end_matches('Z');
        if let Some(micros) = Temporal::Date.parse(trimmed) {
            return Self::Day(micros.div_euclid(DAY_MICROS));
        }
        if let Some(micros) = Temporal::Timestamp.parse(trimmed) {
            return Self::moment(micros.div_euclid(DAY_MICROS), micros.rem_euclid(DAY_MICROS));
        }
        let time = Temporal::Timestamp.parse(&format!("1970-01-01 {trimmed}"));
        match time.filter(|micros| (0..DAY_MICROS).contains(micros)) {
            Some(micros) => Self::Time(micros),
            None => Self::text(text.to_owned()),
        }
    }

    /// The day `day` at `micros` after midnight: a date when it is midnight.
    pub(crate) fn moment(day: i64, micros: i64) -> Self {
        if micros == 0 {
            Self::Day(day)
        } else {
            Self::Instant(day * DAY_MICROS + micros)
        }
    }

    /// The value as text: a whole number without decimals, a date as `YYYY-MM-DD`; `None` for
    /// an empty cell, an error and a formula without value.
    pub(crate) fn shown(&self) -> Option<String> {
        Some(match self {
            Self::Empty | Self::Error(_) | Self::Uncomputed => return None,
            Self::Text(text) => text.clone(),
            Self::Number(number) => number_text(*number),
            Self::Bool(value) => value.to_string(),
            Self::Day(day) => date_text(*day),
            Self::Instant(micros) => Temporal::Timestamp.format(*micros),
            Self::Time(micros) => {
                // The text of a timestamp of 1970-01-01, without its date.
                let text = Temporal::Timestamp.format(*micros);
                text.split_once(' ')
                    .map(|(_, time)| time.to_owned())
                    .unwrap_or(text)
            }
        })
    }
}

/// `number` as text, without decimals when it is whole.
fn number_text(number: f64) -> String {
    // `-0` is written `0`.
    format!("{}", number + 0.0)
}

/// The letters Excel gives the column at `column`, from 0.
pub(crate) fn letters(column: u32) -> String {
    let mut text = String::new();
    let mut rest = column + 1;
    while rest > 0 {
        let digit = u8::try_from((rest - 1) % 26).unwrap_or_default();
        text.insert(0, char::from(b'A' + digit));
        rest = (rest - 1) / 26;
    }
    text
}

/// The name Excel gives the cell at `row` and `column`, both from 0: `B2`.
pub(crate) fn address(row: u32, column: u32) -> String {
    format!("{}{}", letters(column), row + 1)
}

/// The row and column, from 0, of `text`, such as `B4`; the row is `None` in `H`.
pub(crate) fn position(text: &str) -> Option<(Option<u32>, u32)> {
    let digits = text
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(text.len());
    let (letters, row) = text.split_at(digits);
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let mut column = 0_u32;
    for letter in letters.bytes() {
        let digit = letter.to_ascii_uppercase().checked_sub(b'A')?;
        if digit > 25 {
            return None;
        }
        column = column * 26 + u32::from(digit) + 1;
    }
    let row = match row {
        "" => None,
        row => Some(row.parse::<u32>().ok()?.checked_sub(1)?),
    };
    Some((row, column - 1))
}

/// A cell a report names, as Excel names it: `mar.xlsx, Hoja1, B2: "03/03/2026"`
/// (MG-REQ-0461.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellRef {
    /// The file, relative to the location.
    pub file: String,
    /// The sheet; empty for a file that has none, such as a CSV file.
    pub sheet: String,
    /// The name of the cell, such as `B2`, or its record and column.
    pub cell: Text,
    /// What it holds, as text; `None` when a decision on personal data hides it.
    pub shown: Option<String>,
}

impl Told for CellRef {
    fn text(&self) -> Text {
        let mut place = self.file.clone();
        if !self.sheet.is_empty() {
            place.push_str(", ");
            place.push_str(&self.sheet);
        }
        let cell = &self.cell;
        match &self.shown {
            Some(shown) => text!("source-cell-holding", place, cell, shown),
            None => text!("source-cell", place, cell),
        }
    }
}

/// The most cells a report names (MG-REQ-0461.4).
pub(crate) const NAMED: usize = 20;

/// How many cells there are, and the first 20 of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cells {
    /// How many there are.
    pub count: u64,
    /// The first ones, at most 20.
    pub first: Vec<CellRef>,
}

impl Cells {
    /// Counts one more cell, `cell`, built only when it is among the first.
    pub(crate) fn add(&mut self, cell: impl FnOnce() -> CellRef) {
        self.count += 1;
        if self.first.len() < NAMED {
            self.first.push(cell());
        }
    }

    /// Counts the cells of `other`, which come after these.
    pub fn join(&mut self, other: &Self) {
        self.count += other.count;
        let room = NAMED - self.first.len();
        self.first.extend(other.first.iter().take(room).cloned());
    }

    /// The same cells without what they hold (MG-REQ-1031).
    #[must_use]
    pub fn hidden(mut self) -> Self {
        for cell in &mut self.first {
            cell.shown = None;
        }
        self
    }
}

impl Told for Cells {
    fn text(&self) -> Text {
        let mut cells: Vec<Text> = self.first.iter().map(Told::text).collect();
        let more = self.count - self.first.len() as u64;
        if more > 0 {
            cells.push(text!("source-more-cells", more));
        }
        text!(
            "source-listed",
            items = mergus_contracts::Value::Listed(cells, "; ")
        )
    }
}

displayed!(CellRef, Cells);

#[cfg(test)]
mod tests {
    use super::{Value, address, position};

    #[test]
    fn mg_req_0461_7_serials_follow_the_system_of_the_workbook() {
        let shown = |serial: f64, since_1904: bool| {
            Value::serial(serial, false, since_1904).shown().unwrap()
        };
        assert_eq!(shown(1.0, false), "1900-01-01");
        assert_eq!(shown(59.0, false), "1900-02-28");
        assert_eq!(shown(60.0, false), "1900-02-29");
        assert_eq!(shown(61.0, false), "1900-03-01");
        assert_eq!(shown(46_024.0, false), "2026-01-02");
        assert_eq!(shown(44_562.0, true), "2026-01-02");
        assert_eq!(shown(46_024.5, false), "2026-01-02 12:00:00");
        assert_eq!(shown(0.25, false), "06:00:00");
        // The last day of each system, and the serial after it.
        assert_eq!(shown(2_958_465.0, false), "9999-12-31");
        assert_eq!(shown(2_958_466.0, false), "2958466");
        assert_eq!(shown(2_957_003.0, true), "9999-12-31");
        assert_eq!(shown(2_957_004.0, true), "2957004");
        assert_eq!(shown(-1.0, false), "-1");
        assert_eq!(shown(3e9, false), "3000000000");
        // The day of the last half millisecond is the next one.
        assert_eq!(shown(46_023.999_999_999_99, false), "2026-01-02");
        assert!(matches!(Value::serial(60.0, false, false), Value::Text(_)));
        assert_eq!(
            Value::serial(1.5, true, false),
            Value::Text("36:00:00".to_owned())
        );
        assert!(matches!(Value::serial(0.5, true, false), Value::Time(_)));
    }

    #[test]
    fn dates_of_strict_workbooks_are_read() {
        assert!(matches!(Value::iso("2026-01-02"), Value::Day(_)));
        assert!(matches!(Value::iso("2026-01-02T00:00:00"), Value::Day(_)));
        assert!(matches!(
            Value::iso("2026-01-02T03:04:05.5Z"),
            Value::Instant(_)
        ));
        assert!(matches!(Value::iso("03:04:05"), Value::Time(_)));
        assert!(matches!(Value::iso("2026-02-31"), Value::Text(_)));
    }

    #[test]
    fn cells_are_named_as_excel_names_them() {
        for (row, column, name) in [(1, 1, "B2"), (0, 25, "Z1"), (9, 26, "AA10")] {
            assert_eq!(address(row, column), name);
            assert_eq!(position(name), Some((Some(row), column)));
        }
        assert_eq!(address(1_048_575, 16_383), "XFD1048576");
        assert_eq!(position("XFD1"), Some((Some(0), 16_383)));
        assert_eq!(position("H"), Some((None, 7)));
        for wrong in ["", "4", "B0", "AAAA1", "B-1", "é1"] {
            assert_eq!(position(wrong), None, "{wrong}");
        }
    }
}

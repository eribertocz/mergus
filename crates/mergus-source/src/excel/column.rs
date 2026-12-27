//! What the cells of a column are, over every sheet and file of a load, and the raw type they
//! give (MG-REQ-0461.3).

use super::cell::{CellRef, Cells, ROUNDED, Value};
use super::forms::TextForms;
use mergus_contracts::{Text, text};

/// The whole numbers a `BIGINT` and a `DOUBLE` both hold end here: 2^53.
const EXACT: i64 = 1 << 53;

/// The first whole number a `BIGINT` does not hold: 2^63.
const TOO_BIG: f64 = 9_223_372_036_854_775_808.0;

/// The kinds of cells of a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Numbers.
    Number,
    /// Dates, with a time of day or not.
    Day,
    /// Times of day.
    Time,
    /// `TRUE` and `FALSE`.
    Bool,
    /// Texts of no other form.
    Text,
    /// Texts of the form of `decimal`.
    NumberText,
    /// Whole numbers written as text that a `DOUBLE` rounds.
    LongText,
    /// Texts of the form of `dates`.
    DayText,
}

/// The kinds, in the order of the counts of a [`ColumnStats`].
const KINDS: [Kind; 8] = [
    Kind::Number,
    Kind::Day,
    Kind::Time,
    Kind::Bool,
    Kind::Text,
    Kind::NumberText,
    Kind::LongText,
    Kind::DayText,
];

/// The cells of a column that hold something, by what they are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ColumnStats {
    /// The cells of each kind of `KINDS`.
    kinds: [Cells; 8],
    /// Whether a number has decimals.
    fractions: bool,
    /// Whether a whole number is too large for a `BIGINT`.
    huge: bool,
    /// Whether a date has a time of day.
    hours: bool,
    /// The whole numbers of more than 15 digits, which Excel rounded.
    pub rounded: Cells,
}

impl ColumnStats {
    /// Counts `value`, the cell that `cell` names; an empty one says nothing.
    pub(crate) fn add(&mut self, value: &Value, forms: &TextForms, cell: impl Fn() -> CellRef) {
        let kind = match value {
            Value::Empty | Value::Error(_) | Value::Uncomputed => return,
            Value::Number(number) => {
                self.number(*number);
                if number.fract() == 0.0 && number.abs() >= ROUNDED {
                    self.rounded.add(&cell);
                }
                Kind::Number
            }
            Value::Day(_) => Kind::Day,
            Value::Instant(_) => {
                self.hours = true;
                Kind::Day
            }
            Value::Time(_) => Kind::Time,
            Value::Bool(_) => Kind::Bool,
            Value::Text(text) => self.text(text, forms),
        };
        self.kinds[kind as usize].add(cell);
    }

    fn number(&mut self, number: f64) {
        self.fractions |= number.fract() != 0.0;
        self.huge |= number.abs() >= TOO_BIG;
    }

    /// The kind of the text `text`.
    fn text(&mut self, text: &str, forms: &TextForms) -> Kind {
        if let Some(day) = forms.date(text) {
            self.hours |= matches!(day, Value::Instant(_));
            return Kind::DayText;
        }
        if let Some(whole) = forms.whole(text) {
            return if whole.abs() > EXACT {
                Kind::LongText
            } else {
                Kind::NumberText
            };
        }
        match forms.number(text) {
            Some(number) => {
                self.number(number);
                Kind::NumberText
            }
            None => Kind::Text,
        }
    }

    /// Counts the cells of `other`, those of a later sheet or file.
    pub fn join(&mut self, other: &Self) {
        for (cells, more) in self.kinds.iter_mut().zip(&other.kinds) {
            cells.join(more);
        }
        self.fractions |= other.fractions;
        self.huge |= other.huge;
        self.hours |= other.hours;
        self.rounded.join(&other.rounded);
    }

    /// How many cells are of `kind`.
    fn count(&self, kind: Kind) -> u64 {
        self.kinds[kind as usize].count
    }

    /// Whether every cell is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.kinds.iter().all(|cells| cells.count == 0)
    }

    /// The kinds that one raw type holds, by the kind that names them.
    fn family(&self, kind: Kind) -> &'static [Kind] {
        match kind {
            Kind::Number | Kind::NumberText | Kind::LongText if self.fractions || self.huge => {
                &[Kind::Number, Kind::NumberText]
            }
            Kind::Number | Kind::NumberText | Kind::LongText => {
                &[Kind::Number, Kind::NumberText, Kind::LongText]
            }
            Kind::Day | Kind::DayText => &[Kind::Day, Kind::DayText],
            Kind::Time => &[Kind::Time],
            Kind::Bool => &[Kind::Bool],
            Kind::Text => &[Kind::Text, Kind::NumberText, Kind::LongText, Kind::DayText],
        }
    }

    /// The raw type of the column (MG-REQ-0461.3).
    #[must_use]
    pub fn data_type(&self) -> &'static str {
        let whole = |kind| {
            let all: u64 = self.family(kind).iter().map(|kind| self.count(*kind)).sum();
            all > 0 && KINDS.iter().map(|kind| self.count(*kind)).sum::<u64>() == all
        };
        if whole(Kind::Number) {
            if self.fractions || self.huge {
                "DOUBLE"
            } else {
                "BIGINT"
            }
        } else if whole(Kind::Day) {
            if self.hours { "TIMESTAMP" } else { "DATE" }
        } else if whole(Kind::Time) {
            "TIME"
        } else if whole(Kind::Bool) {
            "BOOLEAN"
        } else {
            "VARCHAR"
        }
    }

    /// The cells that made the column `VARCHAR`: those that are not of its commonest kind;
    /// `None` for a column of one kind (MG-REQ-0461.4).
    #[must_use]
    pub fn odd(&self) -> Option<(Text, Cells)> {
        let size =
            |kind: Kind| -> u64 { self.family(kind).iter().map(|kind| self.count(*kind)).sum() };
        let text = self.count(Kind::Text);
        let (common, name) = [
            (Kind::Number, text!("source-common-numbers")),
            (Kind::Day, text!("source-common-dates")),
            (Kind::Time, text!("source-common-times")),
            (Kind::Bool, text!("source-common-booleans")),
        ]
        .into_iter()
        .rev()
        .max_by_key(|(kind, _)| size(*kind))
        .filter(|(kind, _)| size(*kind) >= text)
        .unwrap_or_else(|| (Kind::Text, text!("source-common-text")));
        let mut odd = Cells::default();
        for kind in KINDS {
            if !self.family(common).contains(&kind) {
                odd.join(&self.kinds[kind as usize]);
            }
        }
        (odd.count > 0).then_some((name, odd))
    }

    /// The same cells without what they hold (MG-REQ-1031).
    #[must_use]
    pub fn hidden(mut self) -> Self {
        self.kinds = self.kinds.map(Cells::hidden);
        self.rounded = self.rounded.hidden();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::{CellRef, ColumnStats, TextForms, Value};

    fn stats(values: &[Value]) -> ColumnStats {
        let forms = TextForms {
            dates: Some("%d/%m/%Y".to_owned()),
            decimal: Some(",".to_owned()),
        };
        let mut stats = ColumnStats::default();
        for (row, value) in values.iter().enumerate() {
            stats.add(value, &forms, || CellRef {
                file: "a.xlsx".to_owned(),
                sheet: "S".to_owned(),
                cell: mergus_contracts::Text::verbatim(format!("A{}", row + 1)),
                shown: value.shown(),
            });
        }
        stats
    }

    fn text(text: &str) -> Value {
        Value::Text(text.to_owned())
    }

    #[test]
    fn mg_req_0461_3_the_type_is_that_of_every_cell() {
        let cases = [
            (vec![Value::Number(1.0), Value::Empty], "BIGINT"),
            (vec![Value::Number(1.0), Value::Number(1.5)], "DOUBLE"),
            (vec![Value::Number(1e19)], "DOUBLE"),
            (vec![Value::Bool(true)], "BOOLEAN"),
            (vec![Value::Day(1)], "DATE"),
            (vec![Value::Day(1), Value::Instant(5)], "TIMESTAMP"),
            (vec![Value::Time(5)], "TIME"),
            (vec![Value::Time(5), Value::Day(1)], "VARCHAR"),
            (vec![Value::Number(1.0), text("007")], "VARCHAR"),
            (vec![Value::Number(1.0), text("1.234,5")], "DOUBLE"),
            (vec![Value::Day(1), text("03/12/2026")], "DATE"),
            (vec![text("12345678901234567")], "BIGINT"),
            (vec![text("12345678901234567"), text("0,5")], "VARCHAR"),
            // 2^53, the last whole number that a `DOUBLE` holds as every one before it.
            (vec![text("9007199254740992"), text("0,5")], "DOUBLE"),
            (vec![text("9007199254740993"), text("0,5")], "VARCHAR"),
            (vec![text("a")], "VARCHAR"),
            (vec![], "VARCHAR"),
        ];
        for (values, data_type) in cases {
            assert_eq!(stats(&values).data_type(), data_type, "{values:?}");
        }
    }

    #[test]
    fn mg_req_0461_4_the_cells_that_do_not_fit_are_named() {
        let odd = |values: &[Value]| {
            let odd = stats(values).odd();
            odd.map(|(kind, cells)| format!("{kind}: {cells}"))
        };
        assert_eq!(odd(&[text("a"), text("b")]), None);
        // With `decimal`, the text `5` is a number.
        assert_eq!(
            odd(&[text("a"), text("5")]).as_deref(),
            Some("numbers: a.xlsx, S, A1: \"a\"")
        );
        assert_eq!(
            odd(&[Value::Day(0), Value::Day(1), text("2/30")]).as_deref(),
            Some("dates: a.xlsx, S, A3: \"2/30\"")
        );
        assert_eq!(
            odd(&[text("a"), text("b"), Value::Number(7.0)]).as_deref(),
            Some("text: a.xlsx, S, A3: \"7\"")
        );
        let many = vec![Value::Number(1.0); 30];
        let texts = vec![text("x"); 25];
        let named = odd(&[many, texts].concat()).unwrap();
        assert!(named.ends_with("; and 5 more"), "{named}");
        let rounded = stats(&vec![Value::Number(1e15); 25]).rounded;
        assert_eq!((rounded.count, rounded.first.len()), (25, 20));
        let mut joined = stats(&vec![Value::Number(1e15); 15]);
        joined.join(&stats(&vec![Value::Number(1e15); 15]));
        let rounded = joined.rounded;
        assert_eq!((rounded.count, rounded.first.len()), (30, 20));
        let joined = |first: Value, second: Value| {
            let mut joined = stats(&[first]);
            joined.join(&stats(&[second]));
            joined.data_type()
        };
        assert_eq!(joined(Value::Number(1.0), Value::Number(0.5)), "DOUBLE");
        assert_eq!(joined(Value::Number(1.0), Value::Number(1e19)), "DOUBLE");
        assert_eq!(joined(Value::Day(1), Value::Instant(5)), "TIMESTAMP");
    }

    #[test]
    fn mg_req_0461_3_a_text_with_a_time_of_day_is_a_timestamp() {
        let forms = TextForms {
            dates: Some("%d/%m/%Y %H:%M".to_owned()),
            decimal: None,
        };
        let mut stats = ColumnStats::default();
        let named = || CellRef {
            file: "a.xlsx".to_owned(),
            sheet: "S".to_owned(),
            cell: mergus_contracts::Text::verbatim("A1"),
            shown: None,
        };
        stats.add(&text("03/12/2026 10:30"), &forms, named);
        assert_eq!(stats.data_type(), "TIMESTAMP");
    }

    #[test]
    fn mg_req_1031_a_decision_hides_what_the_cells_hold() {
        assert!(stats(&[Value::Empty]).is_empty());
        let mixed = stats(&[Value::Number(1e15), Value::Number(1.0), text("a@b.co")]);
        assert!(!mixed.is_empty());
        let hidden = mixed.hidden();
        assert_eq!(hidden.rounded.to_string(), "a.xlsx, S, A1");
        let (kind, cells) = hidden.odd().unwrap();
        assert_eq!(
            (kind.to_string(), cells.to_string()),
            ("numbers".to_owned(), "a.xlsx, S, A3".to_owned())
        );
    }
}

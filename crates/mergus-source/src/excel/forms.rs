//! How a number or a date written as text is read, with the keys `decimal` and `dates`
//! (MG-REQ-0461.4). A text of another form is never read as something else.

use mergus_contracts::time::days_of_date;
use serde_json::{Map, Value as Json};

use super::cell::{DAY_MICROS, Value};

/// The keys `dates` and `decimal` of a table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextForms {
    /// `dates`: the form of a date, in the letters of `strftime`, such as `%d/%m/%Y`.
    pub dates: Option<String>,
    /// `decimal`: `,` or `.`, the character before the decimals; the other one groups thousands.
    pub decimal: Option<String>,
}

impl TextForms {
    /// The keys of `options`, which `mergus-project` has validated.
    pub(crate) fn of(options: &Map<String, Json>) -> Self {
        let text = |key: &str| options.get(key).and_then(Json::as_str).map(str::to_owned);
        Self {
            dates: text("dates"),
            decimal: text("decimal"),
        }
    }

    /// Whether neither key is set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.dates.is_none() && self.decimal.is_none()
    }

    /// The number `text` writes; `None` without `decimal`, and for a text of another form, with
    /// leading zeros or with more than the 15 digits a number keeps.
    pub(crate) fn number(&self, text: &str) -> Option<f64> {
        let (whole, fraction) = self.digits(text)?;
        let digits = whole.trim_start_matches('-').len() + fraction.len();
        if digits > 15 {
            return None;
        }
        format!("{whole}.{fraction}0").parse().ok()
    }

    /// The whole number `text` writes, in the same form, of any size a `BIGINT` holds.
    pub(crate) fn whole(&self, text: &str) -> Option<i64> {
        let (whole, fraction) = self.digits(text)?;
        fraction.is_empty().then(|| whole.parse().ok())?
    }

    /// The whole part of the number `text` writes, with its sign and without groups, and its
    /// decimals without the zeros that end them.
    fn digits<'t>(&self, text: &'t str) -> Option<(String, &'t str)> {
        let decimal = self.decimal.as_deref()?;
        let group = if decimal == "," { '.' } else { ',' };
        let text = text.trim();
        let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
        let (whole, fraction) = unsigned.split_once(decimal).unwrap_or((unsigned, "0"));
        let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        let mut groups = whole.split(group);
        let first = groups.next()?;
        let mut number = first.to_owned();
        let mut grouped = false;
        for next in groups {
            grouped = true;
            if next.len() != 3 || !digits(next) {
                return None;
            }
            number.push_str(next);
        }
        if (grouped && first.len() > 3) || !digits(first) || !digits(fraction) {
            return None;
        }
        if number.len() > 1 && number.starts_with('0') {
            return None;
        }
        if text.starts_with('-') {
            number.insert(0, '-');
        }
        Some((number, fraction.trim_end_matches('0')))
    }

    /// The date, or date and time, `text` writes; `None` without `dates` and for a text of
    /// another form or that names no date.
    pub(crate) fn date(&self, text: &str) -> Option<Value> {
        let form = self.dates.as_deref()?;
        let mut rest = text.trim();
        let (mut year, mut month, mut day, mut seconds) = (None, None, None, 0);
        let mut letters = form.chars();
        while let Some(letter) = letters.next() {
            if letter != '%' {
                rest = rest.strip_prefix(letter)?;
                continue;
            }
            let field = letters.next()?;
            let (value, after) = leading_number(rest, if field == 'Y' { 4 } else { 2 })?;
            match field {
                'Y' if rest.len() - after.len() == 4 => year = Some(value),
                // As `strptime`: 69 to 99 are of the 1900s.
                'y' if rest.len() - after.len() == 2 => {
                    year = Some(if value < 69 { 2_000 } else { 1_900 } + value);
                }
                'm' => month = Some(value),
                'd' => day = Some(value),
                'H' if value < 24 => seconds += value * 3_600,
                'M' if value < 60 => seconds += value * 60,
                'S' if value < 60 => seconds += value,
                _ => return None,
            }
            rest = after;
        }
        let days = days_of_date(year?, month?, day?)?;
        rest.is_empty()
            .then(|| Value::moment(days, (seconds * 1_000_000) % DAY_MICROS))
    }
}

/// The number of the first digits of `text`, at most `most`, and what follows them.
fn leading_number(text: &str, most: usize) -> Option<(i64, &str)> {
    let count = text
        .bytes()
        .take(most)
        .take_while(u8::is_ascii_digit)
        .count();
    let (digits, rest) = text.split_at(count);
    Some((digits.parse().ok()?, rest))
}

#[cfg(test)]
mod tests {
    use super::TextForms;

    fn forms(dates: &str, decimal: &str) -> TextForms {
        TextForms {
            dates: Some(dates.to_owned()),
            decimal: Some(decimal.to_owned()),
        }
    }

    #[test]
    fn mg_req_0461_4_a_number_is_read_in_its_form_only() {
        let comma = forms("%d/%m/%Y", ",");
        for (text, number) in [
            ("1.234,50", 1234.5),
            ("1234,5", 1234.5),
            ("-3", -3.0),
            (" 0,5 ", 0.5),
            ("1.234.567", 1_234_567.0),
            ("123456789012345", 123_456_789_012_345.0),
            ("123.456,5", 123_456.5),
        ] {
            assert_eq!(comma.number(text), Some(number), "{text}");
        }
        let wrong = [
            "",
            "-",
            "007",
            "1.23",
            "1234.567,0",
            "1,2,3",
            ",5",
            "5,",
            "1e3",
            "NaN",
            "12 €",
            "1234567890123456",
            "1234567890123,456",
            "1,234.5",
        ];
        for text in wrong {
            assert_eq!(comma.number(text), None, "{text}");
        }
        assert_eq!(forms("", ".").number("1,234.5"), Some(1234.5));
        assert_eq!(TextForms::default().number("1"), None);
        assert!(TextForms::default().is_empty());
        let dates = TextForms {
            decimal: None,
            ..forms("%d", "")
        };
        assert!(!dates.is_empty());
        assert_eq!(
            comma.whole("1.234.567.890.123.456"),
            Some(1_234_567_890_123_456)
        );
        assert_eq!(comma.whole("-5,00"), Some(-5));
        assert_eq!(comma.whole("5,5"), None);
    }

    #[test]
    fn mg_req_0461_4_a_date_is_read_in_its_form_only() {
        let shown = |form: &str, text: &str| {
            let value = forms(form, ",").date(text)?;
            value.shown()
        };
        let day = |text: &str| shown("%d/%m/%Y", text);
        assert_eq!(day("03/12/2026"), Some("2026-12-03".to_owned()));
        assert_eq!(day("3/2/2026"), Some("2026-02-03".to_owned()));
        for text in [
            "31/02/2026",
            "2026-12-03",
            "03/12/26",
            "03/12/2026 10:00",
            "x",
            "",
        ] {
            assert_eq!(day(text), None, "{text}");
        }
        assert_eq!(shown("%y%m%d", "260102"), Some("2026-01-02".to_owned()));
        assert_eq!(
            shown("%d-%m-%Y %H:%M", "03-12-2026 10:30"),
            Some("2026-12-03 10:30:00".to_owned())
        );
        let clock = |text: &str| shown("%d-%m-%Y %H:%M:%S", &format!("03-12-2026 {text}"));
        assert_eq!(clock("10:30:45").as_deref(), Some("2026-12-03 10:30:45"));
        assert_eq!(clock("23:59:59").as_deref(), Some("2026-12-03 23:59:59"));
        for wrong in ["24:00:00", "10:60:00", "10:30:60"] {
            assert_eq!(clock(wrong), None, "{wrong}");
        }
        assert_eq!(shown("%y%m%d", "680102"), Some("2068-01-02".to_owned()));
        assert_eq!(shown("%y%m%d", "690102"), Some("1969-01-02".to_owned()));
        // Two digits of `%y`, never one.
        assert_eq!(shown("%y/%m/%d", "26/1/2"), Some("2026-01-02".to_owned()));
        assert_eq!(shown("%y/%m/%d", "6/1/2"), None);
        assert_eq!(TextForms::default().date("03/12/2026"), None);
    }
}

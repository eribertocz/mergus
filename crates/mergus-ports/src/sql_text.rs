//! The text of an SQL statement, as a type no other text converts into (MG-REQ-0151).

use std::borrow::Cow;
use std::fmt;

use crate::types::is_type;

/// The text of an SQL statement, or of a part of one: the only text that reaches a database
/// (MG-REQ-0151). It is built from:
///
/// - constant text written in the source code, with [`sql!`](crate::sql);
/// - names and literals quoted by [`quote_identifier`](crate::quote_identifier) and the other
///   functions of its module (MG-REQ-0152);
/// - other values of this type, with [`sql!`](crate::sql), [`SqlText::push`] and
///   [`SqlText::join`];
/// - text written outside Mergus, with [`SqlText::external`] only.
///
/// A value is never part of it: it is bound as a parameter (MG-REQ-0007). A text computed at
/// run time does not convert into it:
///
/// ```compile_fail
/// let table = String::from("orders");
/// let query: mergus_ports::SqlText = table.into();
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SqlText(Cow<'static, str>);

impl SqlText {
    /// Wraps `text`, which Mergus did not write: SQL that DuckDB returned, such as the
    /// definition of a macro, and the SQL of the project, such as a model. It is the one way in
    /// for such a text (MG-REQ-0151.3); the check `typed-sql` holds the files that call it.
    #[must_use]
    pub fn external(text: impl Into<String>) -> Self {
        Self(Cow::Owned(text.into()))
    }

    /// Returns the DuckDB type `name` when it is a type DuckDB describes, scalar or nested, as
    /// it writes it, and `None` for any other text.
    #[must_use]
    pub fn column_type(name: &str) -> Option<Self> {
        is_type(name).then(|| Self::external(name))
    }

    /// Returns `count` placeholders of bound parameters: `?, ?, ?`.
    #[must_use]
    pub fn placeholders(count: usize) -> Self {
        Self::join(
            std::iter::repeat_n(Self::constant("?"), count),
            &Self::constant(", "),
        )
    }

    /// Joins `parts` with `separator` between them.
    #[must_use]
    pub fn join<T: AsRef<Self>>(parts: impl IntoIterator<Item = T>, separator: &Self) -> Self {
        let mut joined = Self::default();
        for (index, part) in parts.into_iter().enumerate() {
            if index > 0 {
                joined.push(separator);
            }
            joined.push(part.as_ref());
        }
        joined
    }

    /// Appends `part`.
    pub fn push(&mut self, part: &Self) {
        self.0.to_mut().push_str(&part.0);
    }

    /// Returns the text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns whether the text is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The text of [`sql!`](crate::sql) with no part. Only that macro calls it, with a literal.
    #[doc(hidden)]
    #[must_use]
    pub const fn constant(text: &'static str) -> Self {
        Self(Cow::Borrowed(text))
    }

    /// The text of [`sql!`](crate::sql) with each `{name}` replaced by the part of that name.
    /// Only that macro calls it, with a literal whose placeholders it checked.
    #[doc(hidden)]
    #[must_use]
    pub fn compose(text: &'static str, parts: &[(&str, &Self)]) -> Self {
        let mut composed = String::with_capacity(text.len());
        let mut rest = text;
        while let Some((before, after)) = rest.split_once('{') {
            composed.push_str(before);
            let part = after.split_once('}').and_then(|(name, after)| {
                let (_, part) = parts.iter().find(|(known, _)| *known == name)?;
                Some((part, after))
            });
            if let Some((part, after)) = part {
                composed.push_str(&part.0);
                rest = after;
            } else {
                composed.push('{');
                rest = after;
            }
        }
        composed.push_str(rest);
        Self(Cow::Owned(composed))
    }
}

impl AsRef<Self> for SqlText {
    fn as_ref(&self) -> &Self {
        self
    }
}

impl fmt::Display for SqlText {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<SqlText> for String {
    fn from(text: SqlText) -> Self {
        text.0.into_owned()
    }
}

/// Returns the [`SqlText`](crate::SqlText) of a string literal, whose `{name}` placeholders are
/// replaced by other values of that type, given by name (MG-REQ-0151.1). Every placeholder needs
/// its part and every part its placeholder, or the code does not compile. Any other `{` is text.
///
/// ```
/// use mergus_ports::{SqlText, quote_identifier, sql};
///
/// const COUNT: SqlText = sql!("count(*)");
/// let table = quote_identifier("my orders");
/// let query = sql!("SELECT {what} FROM {table}", what = COUNT, table);
/// assert_eq!(query.as_str(), "SELECT count(*) FROM \"my orders\"");
/// ```
///
/// A text that is not a literal, a part of another type, a missing part and a part of another
/// name do not compile:
///
/// ```compile_fail
/// let query = String::from("SELECT 1");
/// mergus_ports::sql!(query);
/// ```
///
/// ```compile_fail
/// let table = String::from("orders");
/// mergus_ports::sql!("SELECT * FROM {table}", table);
/// ```
///
/// ```compile_fail
/// mergus_ports::sql!("SELECT * FROM {table}");
/// ```
///
/// ```compile_fail
/// let table = mergus_ports::quote_identifier("orders");
/// mergus_ports::sql!("SELECT 1", table);
/// ```
///
/// ```compile_fail
/// let two = mergus_ports::quote_identifier("orders");
/// mergus_ports::sql!("SELECT {one}", two);
/// ```
#[macro_export]
macro_rules! sql {
    ($text:literal $(,)?) => {{
        const { $crate::check_placeholders($text, &[]) };
        $crate::SqlText::constant($text)
    }};
    ($text:literal, $($name:ident $(= $value:expr)?),+ $(,)?) => {{
        const { $crate::check_placeholders($text, &[$(stringify!($name)),+]) };
        $crate::SqlText::compose(
            $text,
            &[$((
                stringify!($name),
                ::core::convert::AsRef::<$crate::SqlText>::as_ref(
                    &$crate::sql!(@part $name $(= $value)?),
                ),
            )),+],
        )
    }};
    (@part $name:ident) => { $name };
    (@part $name:ident = $value:expr) => { $value };
}

/// Fails, when the code is compiled, unless the `{name}` placeholders of `text` are exactly
/// `names`. Only [`sql!`](crate::sql) calls it.
#[doc(hidden)]
#[allow(
    clippy::panic,
    clippy::indexing_slicing,
    reason = "MG-REQ-0151: it runs in the compiler only, where a panic is a compile error"
)]
pub const fn check_placeholders(text: &str, names: &[&str]) {
    let text = text.as_bytes();
    let mut at = 0;
    while at < text.len() {
        if let Some(end) = placeholder(text, at) {
            let mut known = false;
            let mut index = 0;
            while index < names.len() {
                known = known || is_at(text, at + 1, end, names[index].as_bytes());
                index += 1;
            }
            assert!(known, "a placeholder of the SQL text has no part");
            at = end;
        }
        at += 1;
    }
    let mut index = 0;
    while index < names.len() {
        let mut used = false;
        let mut at = 0;
        while at < text.len() {
            if let Some(end) = placeholder(text, at) {
                used = used || is_at(text, at + 1, end, names[index].as_bytes());
            }
            at += 1;
        }
        assert!(used, "a part has no placeholder in the SQL text");
        index += 1;
    }
}

/// The index of the `}` of the placeholder that starts at `at`: `{`, letters, digits and `_`
/// not starting with a digit, or nothing, then `}`.
#[allow(
    clippy::indexing_slicing,
    reason = "MG-REQ-0151: it runs in the compiler only, where a panic is a compile error"
)]
const fn placeholder(text: &[u8], at: usize) -> Option<usize> {
    if text[at] != b'{' {
        return None;
    }
    let mut end = at + 1;
    while end < text.len() {
        match text[end] {
            b'}' if end > at + 1 => return Some(end),
            b'0'..=b'9' if end == at + 1 => return None,
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' => end += 1,
            _ => return None,
        }
    }
    None
}

/// Whether `text` holds exactly `name` from `start` to `end`.
#[allow(
    clippy::indexing_slicing,
    reason = "MG-REQ-0151: it runs in the compiler only, where a panic is a compile error"
)]
const fn is_at(text: &[u8], start: usize, end: usize, name: &[u8]) -> bool {
    if end - start != name.len() {
        return false;
    }
    let mut index = 0;
    while index < name.len() {
        if text[start + index] != name[index] {
            return false;
        }
        index += 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use std::panic::catch_unwind;

    use super::{check_placeholders, is_at, placeholder};

    /// Why `sql!` refuses `text` with the parts `names`, `None` when it takes them.
    fn refused(text: &str, names: &[&str]) -> Option<String> {
        let failure = catch_unwind(|| check_placeholders(text, names)).err()?;
        Some((*failure.downcast::<&str>().unwrap()).to_owned())
    }

    #[test]
    fn mg_req_0151_1_the_placeholders_are_the_parts() {
        for (text, names) in [
            ("", &[][..]),
            ("SELECT 1", &[]),
            ("{a}", &["a"]),
            ("{a}{b_1}", &["b_1", "a"]),
            ("SELECT {a}, {b} FROM {a}", &["a", "b"]),
            // Any other brace is text.
            ("SELECT {'a': 1}, {}, {1}, {", &[]),
            ("{{a}}", &["a"]),
        ] {
            assert_eq!(refused(text, names), None, "{text} {names:?}");
        }
        let no_part = "a placeholder of the SQL text has no part";
        let no_placeholder = "a part has no placeholder in the SQL text";
        for (text, names, reason) in [
            ("{a}", &[][..], no_part),
            ("SELECT {a}", &["b"], no_part),
            ("{a}{b}", &["a"], no_part),
            ("{b}{a}", &["a"], no_part),
            ("{ab}", &["a"], no_part),
            ("{ab}", &["ac"], no_part),
            ("SELECT 1", &["a"], no_placeholder),
            ("{a}", &["a", "b"], no_placeholder),
            ("{a}", &["b", "a"], no_placeholder),
            ("a", &["a"], no_placeholder),
        ] {
            assert_eq!(refused(text, names).as_deref(), Some(reason), "{text}");
        }
    }

    #[test]
    fn mg_req_0151_1_a_placeholder_is_a_name_between_braces() {
        for (text, end) in [
            ("{a}", Some(2)),
            ("{_a1Z}.", Some(5)),
            ("{z9}", Some(3)),
            ("{A0}", Some(3)),
            ("a}", None),
            ("{}", None),
            ("{1a}", None),
            ("{a b}", None),
            ("{a", None),
            ("{", None),
        ] {
            assert_eq!(placeholder(text.as_bytes(), 0), end, "{text}");
        }
        assert_eq!(placeholder(b"x {ab}", 2), Some(5));
    }

    #[test]
    fn mg_req_0151_1_a_name_is_compared_whole() {
        let text = b"{abc}";
        assert!(is_at(text, 1, 4, b"abc"));
        for (start, end, name) in [
            (1, 4, &b"abd"[..]),
            (1, 4, b"xbc"),
            (1, 4, b"axc"),
            (1, 4, b"ab"),
            (1, 3, b"abc"),
            (2, 4, b"ab"),
        ] {
            assert!(!is_at(text, start, end, name), "{start} {end} {name:?}");
        }
    }
}

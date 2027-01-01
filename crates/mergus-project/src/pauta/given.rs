//! The names that a declaration gives to the columns of a loaded table, which keeps those of its
//! source (MG-REQ-0609.7).

use std::collections::BTreeSet;

use mergus_ports::{SqlText, quote_identifier, sql};

use super::{Declaration, comparable, nfc};
use crate::sql::type_sql;

/// The most characters of a name of Pauta.
const LONGEST: usize = 63;

/// The name of each of the columns `given`, in their order, as a declaration writes it: its own, or,
/// when Pauta does not take it, the same with `_` in place of each character that is not accepted,
/// cut to 63, and with a number when another column has it.
///
/// # Examples
///
/// ```
/// use mergus_project::accepted_columns;
///
/// let names = accepted_columns(["Order Date", "Order_Date", "id"]);
/// assert_eq!(names, ["Order_Date_2", "Order_Date", "id"]);
/// ```
#[must_use]
pub fn accepted_columns<'g>(given: impl IntoIterator<Item = &'g str>) -> Vec<String> {
    let given: Vec<String> = given.into_iter().map(nfc).collect();
    // The column whose own name is accepted keeps it, wherever it is.
    let own = given.iter().filter(|name| is_accepted(name));
    let mut taken: BTreeSet<String> = own.map(|name| comparable(name)).collect();
    let mut names = Vec::with_capacity(given.len());
    for name in given {
        if is_accepted(&name) {
            names.push(name);
            continue;
        }
        let plain: String = name
            .chars()
            .map(|it| if is_refused(it) { '_' } else { it })
            .collect();
        let plain = if plain.is_empty() {
            "_".to_owned()
        } else {
            plain
        };
        let mut wanted = cut(&plain, LONGEST);
        let mut number: u32 = 2;
        while !taken.insert(comparable(&wanted)) {
            let end = format!("_{number}");
            wanted = format!("{}{end}", cut(&plain, LONGEST.saturating_sub(end.len())));
            number = number.saturating_add(1);
        }
        names.push(wanted);
    }
    names
}

/// The first `most` characters of `name`.
fn cut(name: &str, most: usize) -> String {
    name.chars().take(most).collect()
}

/// Whether Pauta takes `name` for a column.
fn is_accepted(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= LONGEST && !name.chars().any(is_refused)
}

/// Whether the name of a column cannot have `character`.
fn is_refused(character: char) -> bool {
    character.is_whitespace()
        || character.is_control()
        || matches!(
            character,
            '.' | '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
        )
}

impl Declaration {
    /// Each declared column with the name it has among `given`, the columns of the loaded table, in
    /// the order declared; one that is not there is left out.
    #[must_use]
    pub fn connected<'d, 'g>(&'d self, given: &[&'g str]) -> Vec<(&'d str, &'g str)> {
        let accepted = accepted_columns(given.iter().copied());
        let found = self.columns.iter().filter_map(|column| {
            let name = comparable(&column.name);
            let at = accepted.iter().position(|it| comparable(it) == name)?;
            Some((column.name.as_str(), *given.get(at)?))
        });
        found.collect()
    }
}

impl Declaration {
    /// The declared columns, in their types, for a query that reads a table that has them.
    #[must_use]
    pub fn own_columns(&self) -> SqlText {
        let own = self.columns.iter().map(|column| column.name.as_str());
        self.cast(own)
    }

    /// The declared columns, in their types, for a query that reads the loaded table of this
    /// declaration, whose columns are `given`; `None` when it lacks one.
    #[must_use]
    pub fn columns_of(&self, given: &[&str]) -> Option<SqlText> {
        let connected = self.connected(given);
        let all = connected.len() == self.columns.len();
        all.then(|| self.cast(connected.into_iter().map(|(_, raw)| raw)))
    }

    /// Each declared column from the one of `given` in its place.
    fn cast<'g>(&self, given: impl Iterator<Item = &'g str>) -> SqlText {
        let columns = self.columns.iter().zip(given).map(|(column, given)| {
            sql!(
                "CAST({given} AS {data_type}) AS {declared}",
                given = quote_identifier(given),
                data_type = type_sql(&column.data_type),
                declared = quote_identifier(&column.name)
            )
        });
        SqlText::join(columns, &sql!(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::accepted_columns;

    #[test]
    fn mg_req_0609_7_a_name_that_pauta_refuses_is_written_with_what_it_takes() {
        let long = "é".repeat(64);
        let names = accepted_columns([
            "Order Date",
            "order?date",
            "a.b",
            "",
            long.as_str(),
            "año",
            "ORDER_DATE",
        ]);
        let cut = "é".repeat(63);
        assert_eq!(
            names,
            [
                "Order_Date_2",
                "order_date_3",
                "a_b",
                "_",
                cut.as_str(),
                "año",
                "ORDER_DATE"
            ]
        );
    }

    #[test]
    fn mg_req_0609_7_a_number_fits_in_the_longest_name() {
        let long = format!("{}?", "a".repeat(62));
        let same = format!("{}_", "a".repeat(62));
        let names = accepted_columns([long.as_str(), same.as_str()]);
        assert_eq!(names, [format!("{}_2", "a".repeat(61)), same]);
    }
}

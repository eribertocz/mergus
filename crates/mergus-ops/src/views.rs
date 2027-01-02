//! The views that a session of operations reads its tables by: each one under the name of its
//! table, with the types of the contract. To make one, DuckDB reads the schema of the database, so
//! a session makes only those that its queries read.

use std::collections::BTreeSet;

use crate::tables::{TABLES, Table};

/// The views of a session.
#[derive(Default)]
pub(crate) struct Views {
    /// Whether the tables are there and of the version this Mergus reads.
    opened: bool,
    /// The tables whose view the session has.
    made: BTreeSet<&'static str>,
}

impl Views {
    /// Says that the tables are there: from now on a query can read a view.
    pub(crate) fn open(&mut self) {
        self.opened = true;
    }

    /// The tables whose view `sql` reads and the session lacks.
    pub(crate) fn lacking(&self, sql: &str) -> Vec<&'static Table> {
        let lacks = |table: &&Table| {
            self.opened && !self.made.contains(table.name) && reads(sql, table.name)
        };
        TABLES.iter().filter(lacks).collect()
    }

    /// Says that the session has the view of `table`.
    pub(crate) fn add(&mut self, table: &Table) {
        self.made.insert(table.name);
    }

    /// Says that a transaction went back, and the views it made with it. Those from before it are
    /// there, and are made again.
    pub(crate) fn forget(&mut self) {
        self.made.clear();
    }
}

/// Whether `sql` can read the view of `table`: it says the name, and not only as the last part of
/// a qualified one.
fn reads(sql: &str, table: &str) -> bool {
    sql.match_indices(table)
        .any(|(at, _)| !sql[..at].ends_with(".\""))
}

#[cfg(test)]
mod tests {
    use super::Views;

    fn names(views: &Views, sql: &str) -> Vec<&'static str> {
        views.lacking(sql).iter().map(|table| table.name).collect()
    }

    #[test]
    fn mg_req_0536_a_session_makes_the_views_that_it_reads_once() {
        let sql = "INSERT INTO \"operations\".\"main\".\"steps\" SELECT run_id FROM runs";
        let mut views = Views::default();
        assert!(names(&views, sql).is_empty());
        views.open();
        assert_eq!(names(&views, sql), ["runs"]);
        for table in views.lacking(sql) {
            views.add(table);
        }
        assert!(names(&views, sql).is_empty());
        assert_eq!(names(&views, "SELECT 1 FROM runs JOIN steps"), ["steps"]);
        views.forget();
        assert_eq!(names(&views, sql), ["runs"]);
    }
}

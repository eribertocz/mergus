//! The failures and warnings of an incremental load (MG-REQ-0415.2, MG-REQ-0420.2).

use mergus_contracts::{Text, Told, displayed, text};
use mergus_ports::PortError;

/// Why a table could not be read incrementally.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ExtractError {
    /// A table declares `deletes = { column = "<name>" }` and the source has no such column
    /// (MG-REQ-0415.2). Nothing of the table was read.
    MissingDeleteColumn {
        /// The source.
        source_name: String,
        /// The declared table.
        table: String,
        /// The delete column.
        column: String,
    },
    /// A table declares a delete detection it cannot run: `compare` without `key`, or
    /// `delete_window` without an incremental column of a date or time type
    /// (MG-REQ-0415.4). Nothing of the table was read.
    DeletesNotRunnable {
        /// The source.
        source_name: String,
        /// The declared table.
        table: String,
        /// `deletes` or `delete_window`.
        option: &'static str,
        /// Why it cannot run.
        reason: Text,
    },
    /// Rows of a keyed table have a NULL in a key column, which keyset chunks never reach
    /// (MG-REQ-0417.1). Counted before the first chunk; nothing of the table was read.
    NullKeys {
        /// The source.
        source_name: String,
        /// The declared table.
        table: String,
        /// The key columns.
        key: Vec<String>,
        /// How many rows have a NULL in a key column.
        count: u64,
    },
    /// The source or the rows read failed.
    Port(#[from] PortError),
}

impl ExtractError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008); that of its port error for a port
    /// failure (MG-REQ-0153), and that of a source that cannot be read when it has none, such as
    /// one whose table is gone; `None` when it was cancelled.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::MissingDeleteColumn { .. } => Some("MG-0411"),
            Self::DeletesNotRunnable { .. } => Some("MG-0413"),
            Self::NullKeys { .. } => Some("MG-0420"),
            Self::Port(PortError::Cancelled) => None,
            Self::Port(error) => error.code().or(Some("MG-0408")),
        }
    }
}

impl Told for ExtractError {
    fn text(&self) -> Text {
        match self {
            Self::MissingDeleteColumn {
                source_name,
                table,
                column,
            } => text!(
                "source-missing-delete-column",
                table,
                source_name,
                column = format!("{:?}", column),
                column2 = column
            ),
            Self::DeletesNotRunnable {
                source_name,
                table,
                option,
                reason,
            } => text!(
                "source-deletes-not-runnable",
                table,
                source_name,
                option,
                reason
            ),
            Self::NullKeys {
                source_name,
                table,
                key,
                count,
            } => text!(
                "source-null-keys",
                table,
                source_name,
                count,
                columns = key_list(key)
            ),
            Self::Port(error) => error.text(),
        }
    }
}

displayed!(ExtractError);

/// The key columns, each quoted in backticks: `` `a`, `b` ``.
fn key_list(key: &[String]) -> String {
    key.iter()
        .map(|column| format!("`{column}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Rows that arrived with an incremental value older than `watermark − overlap`, found by a
/// `compare` and not loaded (MG-REQ-0420). A warning: it never changes the exit code.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct LateRows {
    /// The source.
    pub source_name: String,
    /// The declared table.
    pub table: String,
    /// How many rows arrived late.
    pub count: u64,
    /// `watermark − overlap`, the start of the reads, in DuckDB's text.
    pub since: String,
    /// The oldest incremental value of the late rows, in DuckDB's text.
    pub oldest: String,
}

impl LateRows {
    /// Returns the `MG-####` code of the warning (MG-REQ-0420.2).
    #[must_use]
    pub fn code(&self) -> &'static str {
        "MG-0412"
    }
}

impl Told for LateRows {
    fn text(&self) -> Text {
        text!(
            "source-late-rows",
            source_name = &self.source_name,
            table = &self.table,
            count = &self.count,
            since = &self.since,
            oldest = &self.oldest
        )
    }
}

displayed!(LateRows);

//! `partition_by` in DuckDB syntax, `date_trunc('<grain>', <column>)` (MG-REQ-0658).

use std::fmt;

use crate::is_valid_name;

/// The grains of a period (MG-REQ-0658).
const GRAINS: [&str; 5] = ["day", "week", "month", "quarter", "year"];

/// The option that gives the period of each row (MG-REQ-0658), as a folder `mergus.toml` names
/// it.
pub const PARTITION_BY: &str = "partition_by";

/// The period column of a model and the grain of its periods. It shows as
/// `date_trunc('<grain>', <column>)`, the form of every option and message Mergus writes
/// (MG-REQ-0658.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartitionBy {
    /// The column, a name of MG-REQ-0305.
    pub column: String,
    /// The grain: `day`, `week`, `month`, `quarter` or `year`.
    pub grain: String,
}

impl PartitionBy {
    /// Reads `date_trunc('<grain>', <column>)`, `date_trunc` in any case, with any space around
    /// its parts; `None` for any other expression (MG-REQ-0658.1).
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (name, arguments) = text.split_once('(')?;
        if !name.trim_end().eq_ignore_ascii_case("date_trunc") {
            return None;
        }
        let (grain, column) = arguments.strip_suffix(')')?.split_once(',')?;
        let grain = grain.trim().strip_prefix('\'')?.strip_suffix('\'')?;
        let column = column.trim();
        (is_valid_name(column) && GRAINS.contains(&grain)).then(|| Self {
            column: column.to_owned(),
            grain: grain.to_owned(),
        })
    }
}

impl fmt::Display for PartitionBy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "date_trunc('{}', {})", self.grain, self.column)
    }
}

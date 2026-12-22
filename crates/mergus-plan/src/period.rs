//! The period column of a model, read from its `partition_by`. The periods themselves are those
//! of [`mergus_contracts::time`].

pub(crate) use mergus_contracts::time::merge;
pub use mergus_contracts::time::{Grain, Instant, Range};
use mergus_project::{PARTITION_BY, PartitionBy};
use serde_json::Value;

/// The period column and the grain of `partition`, a value of `partition_by` in either of its
/// forms (MG-REQ-0658); `None` for any other text.
pub(crate) fn period_of(partition: &str) -> Option<(String, Grain)> {
    let by = PartitionBy::parse(partition)?;
    let grain = Grain::named(&by.grain)?;
    Some((by.column, grain))
}

/// The value of the option `name` as the hashes of a model take it: `value`, or for
/// `partition_by` its text `<column>:<grain>`, whatever its form. Both forms therefore give
/// the same fingerprint (MG-REQ-0658.3), which is that of the releases that had only one.
pub(crate) fn hashed(name: &str, value: &Value) -> Value {
    let by = (name == PARTITION_BY)
        .then(|| value.as_str().and_then(PartitionBy::parse))
        .flatten();
    by.map_or_else(
        || value.clone(),
        |by| Value::from(format!("{}:{}", by.column, by.grain)),
    )
}

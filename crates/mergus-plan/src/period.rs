//! The period column of a model, read from its `partition_by`. The periods themselves are those
//! of [`mergus_contracts::time`].

use mergus_contracts::time::Interval;
pub(crate) use mergus_contracts::time::merge;
pub use mergus_contracts::time::{Grain, Instant, Range};
use mergus_project::{PARTITION_BY, PartitionBy};
use serde_json::Value;

/// The period column and the grain of `partition`, a value of `partition_by` (MG-REQ-0658);
/// `None` for any other text.
pub(crate) fn period_of(partition: &str) -> Option<(String, Grain)> {
    let by = PartitionBy::parse(partition)?;
    let grain = Grain::named(&by.grain)?;
    Some((by.column, grain))
}

/// The value of the option `name` as the hashes of a model take it: `value`, or for
/// `partition_by`, `fresh` and `wall_time` a compact text that no spacing or letter case of
/// the value changes: `<column>:<grain>` and `<n>s|m|h|d`.
pub(crate) fn hashed(name: &str, value: &Value) -> Value {
    let text = value.as_str().and_then(|text| match name {
        PARTITION_BY => PartitionBy::parse(text).map(|by| format!("{}:{}", by.column, by.grain)),
        "fresh" | "wall_time" => Interval::parse(text).map(|duration| duration.compact()),
        _ => None,
    });
    text.map_or_else(|| value.clone(), Value::from)
}

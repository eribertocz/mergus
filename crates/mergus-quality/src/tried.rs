//! How one example of a model ended, and what it says when it is not met (MG-REQ-0660.1).

use mergus_contracts::text;
use mergus_project::{Difference, Fault, Rule};

/// The most rows of each kind that a message names.
const SHOWN: usize = 10;

/// How one example of a model ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tried {
    /// The name of the example.
    pub example: String,
    /// Its line in the declaration, from 1.
    pub line: usize,
    /// What is different, both lists empty when it is met.
    pub difference: Difference,
}

impl Tried {
    /// Whether it gave what it expects.
    #[must_use]
    pub fn is_met(&self) -> bool {
        self.difference == Difference::default()
    }

    /// That the example of the declaration at `path` is not met (`T210`), naming the first rows.
    #[must_use]
    pub fn fault(&self, path: &str) -> Fault {
        let some = |rows: &[String]| {
            let more = rows.len().saturating_sub(SHOWN);
            let rows = rows.iter().take(SHOWN).map(|row| format!("\n  {row}"));
            text!(
                "quality-example-rows",
                rows = rows.collect::<String>(),
                count = more
            )
        };
        let (name, missing, extra) = (
            &self.example,
            some(&self.difference.missing),
            some(&self.difference.extra),
        );
        let of = &self.difference;
        let detail = match (of.missing.is_empty(), of.extra.is_empty()) {
            (_, true) => text!("quality-example-missing", name, missing),
            (true, _) => text!("quality-example-extra", name, extra),
            _ => text!("quality-example-both", name, missing, extra),
        };
        Fault {
            rule: Rule::T210,
            path: path.to_owned(),
            line: Some(self.line),
            column: None,
            detail,
        }
    }
}

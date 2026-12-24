//! What a join leaves of the columns of its two sides, for a `*` (MG-REQ-1035.2).

use std::collections::BTreeSet;
use std::ops::Range;

use serde_json::{Map, Value};

use super::relation::{Scope, is_repeated, passes};
use super::{LineageEntry, members, text};

/// One join of a `FROM` clause.
pub(super) struct Join {
    /// Its relations on the left, by their positions in the scope.
    left: Range<usize>,
    /// Those on the right.
    right: Range<usize>,
    /// The columns it merges, lowercase; `None` for a `NATURAL` join, which the parse does not
    /// name.
    merged: Option<Vec<String>>,
    /// Whether it gives no column of the right side.
    is_filter: bool,
}

impl Join {
    /// The join `node` of the relations at `left` and `right`; `None` when it does not resolve.
    pub(super) fn of(
        node: &Map<String, Value>,
        left: Range<usize>,
        right: Range<usize>,
    ) -> Option<Self> {
        let using = members::list(node, "using_columns")?.iter();
        let using = using.map(|column| Some(column.as_str()?.to_lowercase()));
        let using: Vec<String> = using.collect::<Option<_>>()?;
        Some(Self {
            left,
            right,
            merged: (text(node, "ref_type") != "NATURAL").then_some(using),
            is_filter: matches!(text(node, "join_type"), "SEMI" | "ANTI"),
        })
    }
}

/// Whether one of `joins` merges the column `name`, lowercase, of the relation at `index`.
pub(super) fn merges(joins: &[Join], index: usize, name: &str) -> bool {
    let of_relation = |join: &&Join| (join.left.start..join.right.end).contains(&index);
    let mut columns = joins
        .iter()
        .filter(|join| !join.is_filter)
        .filter(of_relation)
        .flat_map(|join| join.merged.iter().flatten());
    columns.any(|column| column == name)
}

/// The entries of each relation of `scope` that a `*` over all of them passes. A column that a
/// join merges is one column, in the place of the one on the left, with the input columns of
/// both; a `SEMI` or `ANTI` join gives those of the left side alone. `None` when the parse does
/// not say which columns a join merges.
pub(super) fn joined(scope: &Scope<'_>) -> Option<Vec<Vec<LineageEntry>>> {
    let relations = scope.relations.iter();
    let mut entries: Vec<Vec<LineageEntry>> = relations.map(|it| it.entries.clone()).collect();
    for join in &scope.joins {
        let merged = join.merged.as_ref()?;
        if join.is_filter {
            entries[join.right.clone()].iter_mut().for_each(Vec::clear);
            continue;
        }
        for column in merged {
            merge(&mut entries[join.left.start..join.right.end], column)?;
        }
    }
    Some(entries)
}

/// Makes one column of every `column` of `relations`; `None` when one relation may have two.
fn merge(relations: &mut [Vec<LineageEntry>], column: &str) -> Option<()> {
    let mut sources = BTreeSet::new();
    for entries in relations.iter_mut() {
        if is_repeated(entries, column) {
            return None;
        }
        passes(entries, column, &mut sources);
        entries.retain_mut(|entry| match entry {
            LineageEntry::Column { name, .. } => name != column,
            LineageEntry::Star { except, .. } => {
                except.insert(column.to_owned());
                true
            }
        });
    }
    let name = column.to_owned();
    relations
        .first_mut()?
        .push(LineageEntry::Column { name, sources });
    Some(())
}

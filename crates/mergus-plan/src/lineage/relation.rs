//! The relations of a `FROM` clause and the columns they have (MG-REQ-1035.2).

use std::collections::{BTreeMap, BTreeSet};

use mergus_project::is_one_with;
use serde_json::{Map, Value};

use super::join::Join;
use super::{Cte, InputColumn, LineageEntry, members, query, text};

/// The name DuckDB gives a subquery without an alias, a number after it from the second on.
const UNNAMED: &str = "unnamed_subquery";

/// One relation of a `FROM` clause.
pub(super) struct Relation {
    /// Its alias, or the name of its table, lowercase; empty for a subquery without one.
    alias: String,
    /// The schema of its table, lowercase; empty when it has none or an alias hides it.
    pub(super) schema: String,
    /// Its columns.
    pub(super) entries: Vec<LineageEntry>,
}

impl Relation {
    /// Whether `name`, lowercase, names this relation.
    pub(super) fn is_named(&self, name: &str) -> bool {
        if self.alias.is_empty() {
            let number = name.strip_prefix(UNNAMED);
            return number.is_some_and(|number| number.chars().all(|digit| digit.is_ascii_digit()));
        }
        self.alias == name
    }
}

/// The relations a query sees: its own, then those of the queries around it, which a subquery
/// in `FROM` may read.
#[derive(Default)]
pub(super) struct Scope<'a> {
    pub(super) relations: Vec<Relation>,
    /// The joins of its own relations, each after those inside it.
    pub(super) joins: Vec<Join>,
    pub(super) outer: Option<&'a Scope<'a>>,
}

/// Whether some entries have a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Found {
    /// None has it.
    No,
    /// An input table, whose columns the parse does not know, may have it.
    Possible,
    /// They have it.
    Certain,
}

impl Scope<'_> {
    /// Adds to `sources` the input columns the reference `names` may name in the relations of
    /// this scope, and returns whether they have it; `None` when it may be a whole row, or when
    /// it is not a column of a relation.
    pub(super) fn find(
        &self,
        names: &[String],
        sources: &mut BTreeSet<InputColumn>,
    ) -> Option<Found> {
        let (schema, qualifier, name) = match names {
            [name] => {
                let found = self.columns(|_| true, name, sources);
                let row = found != Found::Certain && self.has(name);
                return (!row).then_some(found);
            }
            [qualifier, name] => (None, qualifier, name),
            [schema, qualifier, name] => (Some(schema), qualifier, name),
            _ => return None,
        };
        let is_meant = |relation: &Relation| {
            relation.is_named(qualifier) && schema.is_none_or(|schema| relation.schema == *schema)
        };
        let found = self.columns(is_meant, name, sources);
        if found == Found::Certain {
            return Some(found);
        }
        // `a.b` may also be the row of the table `b` of the schema `a`.
        let is_row = schema.is_none()
            && self
                .relations
                .iter()
                .any(|relation| relation.schema == *qualifier && relation.is_named(name));
        // `a.b` may be a field of a column of `a`, whose own columns are all known, and `a.b.c`
        // one of the column `b` of `a`.
        let is_field = match schema {
            None => found == Found::No && self.has(qualifier),
            Some(schema) => self.has(schema),
        };
        if is_row || is_field {
            return None;
        }
        // The first name may be a column that has fields, when no table has the last one.
        self.columns(|_| true, schema.unwrap_or(qualifier), sources);
        Some(found)
    }

    /// Whether a relation is named `name`.
    fn has(&self, name: &str) -> bool {
        self.relations
            .iter()
            .any(|relation| relation.is_named(name))
    }

    /// Adds to `sources` the input columns that the relations `is_meant` accepts give the
    /// column `name`, and returns whether they have it.
    fn columns(
        &self,
        is_meant: impl Fn(&Relation) -> bool,
        name: &str,
        sources: &mut BTreeSet<InputColumn>,
    ) -> Found {
        self.relations
            .iter()
            .filter(|relation| is_meant(relation))
            .map(|relation| passes(&relation.entries, name, sources))
            .max()
            .unwrap_or(Found::No)
    }
}

/// Adds to `sources` the input columns that `entries` give the column `name`, and returns
/// whether they have it.
pub(super) fn passes(
    entries: &[LineageEntry],
    name: &str,
    sources: &mut BTreeSet<InputColumn>,
) -> Found {
    let mut found = Found::No;
    for entry in entries.iter().filter(|entry| may_be(entry, name)) {
        match entry {
            LineageEntry::Column {
                sources: passed, ..
            } => {
                sources.extend(passed.iter().cloned());
                found = Found::Certain;
            }
            LineageEntry::Star { input, .. } => {
                sources.insert(InputColumn {
                    input: input.clone(),
                    column: name.to_owned(),
                });
                found = found.max(Found::Possible);
            }
        }
    }
    // The second of two columns `run_id` is `run_id_1`.
    let first = name
        .rsplit_once('_')
        .filter(|(_, number)| is_number(number));
    if let Some((first, _)) = first
        && is_repeated(entries, first)
    {
        found = found.max(passes(entries, first, sources).min(Found::Possible));
    }
    found
}

/// Whether `text` is a number.
fn is_number(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|digit| digit.is_ascii_digit())
}

/// Whether `entry` is, or may hold, the column `name`.
fn may_be(entry: &LineageEntry, name: &str) -> bool {
    match entry {
        LineageEntry::Column { name: output, .. } => output == name,
        LineageEntry::Star { except, .. } => !except.contains(name),
    }
}

/// Whether two of `entries` may be columns named `name`, so that DuckDB numbers the second.
pub(super) fn is_repeated(entries: &[LineageEntry], name: &str) -> bool {
    entries.iter().filter(|entry| may_be(entry, name)).count() > 1
}

/// `entries`, the output of a query, under the names that what reads it sees: when the parse
/// names every column, the second `x` is `x_1`, as DuckDB names it inside a query. `None` when a column already
/// has that name, which DuckDB numbers in another way.
pub(super) fn numbered(mut entries: Vec<LineageEntry>) -> Option<Vec<LineageEntry>> {
    let names: Option<BTreeSet<String>> = entries
        .iter()
        .map(|entry| match entry {
            LineageEntry::Column { name, .. } => Some(name.clone()),
            LineageEntry::Star { .. } => None,
        })
        .collect();
    let Some(names) = names else {
        return Some(entries);
    };
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for entry in &mut entries {
        if let LineageEntry::Column { name, .. } = entry {
            let earlier = seen.entry(name.clone()).or_default();
            if *earlier > 0 {
                *name = format!("{name}_{earlier}");
                if names.contains(name) {
                    return None;
                }
            }
            *earlier += 1;
        }
    }
    Some(entries)
}

/// Adds the relations of the `FROM` item `from` to `scope`; `None` when one does not resolve.
pub(super) fn from_table(from: &Value, ctes: &[Cte], scope: &mut Scope<'_>) -> Option<()> {
    let from = from.as_object()?;
    let kind = text(from, "type");
    members::relation(from, kind)?;
    if !members::list(from, "column_name_alias")?.is_empty() {
        return None;
    }
    match kind {
        "EMPTY" => Some(()),
        "BASE_TABLE" => {
            scope.relations.push(base_table(from, ctes)?);
            Some(())
        }
        "SUBQUERY" => {
            let statement = from.get("subquery")?.as_object()?;
            members::query(statement)?;
            let body = statement.get("node")?;
            // It may read the relations before it, as with `LATERAL`.
            let entries = query(body, ctes, Some(scope))?;
            scope.relations.push(Relation {
                alias: text(from, "alias").to_lowercase(),
                schema: String::new(),
                entries,
            });
            Some(())
        }
        "JOIN" => {
            let start = scope.relations.len();
            from_table(from.get("left")?, ctes, scope)?;
            let middle = scope.relations.len();
            from_table(from.get("right")?, ctes, scope)?;
            let join = Join::of(from, start..middle, middle..scope.relations.len())?;
            scope.joins.push(join);
            Some(())
        }
        _ => None,
    }
}

/// The relation of the base table `from`: the CTE it names, or every column of the input
/// table; `None` for a table of another catalog.
fn base_table(from: &Map<String, Value>, ctes: &[Cte]) -> Option<Relation> {
    let [catalog, schema, table, alias] = ["catalog_name", "schema_name", "table_name", "alias"]
        .map(|key| text(from, key).to_lowercase());
    if !catalog.is_empty() {
        return None;
    }
    let written = text(from, "table_name");
    let cte = schema
        .is_empty()
        .then(|| {
            ctes.iter()
                .rev()
                .find(|(name, _)| is_one_with(name, written))
        })
        .flatten();
    let entries = match cte {
        Some((_, entries)) => entries.clone(),
        None => vec![LineageEntry::Star {
            input: if schema.is_empty() {
                table.clone()
            } else {
                format!("{schema}.{table}")
            },
            except: BTreeSet::new(),
        }],
    };
    Some(if alias.is_empty() {
        Relation {
            alias: table,
            schema,
            entries,
        }
    } else {
        Relation {
            alias,
            schema: String::new(),
            entries,
        }
    })
}

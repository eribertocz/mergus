//! The rules between the fields of a declaration and between files, `T101` to `T116`, one
//! function for each group (`vendor/pauta/spec/errors.md`).

mod checks;

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::{Text, text};

use checks::{checks, examples};

use super::declaration::{Declaration, Input, PYTHON, Parts};
use super::fault::{Fault, Rule};
use super::types::DataType;
use super::yaml::Node;
use super::{comparable, script};
use crate::{RAW, closest_name};

/// The declarations of a project, by their names, which every reference writes the same way.
pub(super) type Tables<'a> = BTreeMap<&'a str, &'a Declaration>;

/// What one declaration breaks: a rule, the line and what to do.
type Found = Vec<(Rule, usize, Text)>;

/// Every rule between fields and between files that `declarations` break, in their order.
pub(super) fn problems(declarations: &[Declaration]) -> Vec<Fault> {
    let named = declarations.iter().map(|it| (it.name.as_str(), it));
    let tables: Tables<'_> = named.collect();
    let looped = in_a_loop(&tables);
    let mut schemas: BTreeMap<String, &str> = BTreeMap::new();
    let mut faults = Vec::new();
    for own in declarations {
        let mut found = Found::new();
        let first = schemas
            .entry(comparable(own.schema()))
            .or_insert(own.schema());
        if *first != own.schema() {
            let detail = text!(
                "project-pauta-schema-case",
                schema = own.schema(),
                first = *first
            );
            found.push((Rule::T110, own.line_of(&["name"]), detail));
        }
        own_names(own, &mut found);
        inputs(own, &tables, &mut found);
        personal(own, &tables, &mut found);
        if let Some(parts) = &own.parts {
            separated(own, parts, &tables, &mut found);
        }
        history(own, &mut found);
        identifying(own, &mut found);
        checks(own, &tables, &mut found);
        examples(own, &tables, &mut found);
        if looped.contains(own.name.as_str()) {
            found.push((
                Rule::T102,
                own.line_of(&["inputs"]),
                text!("project-pauta-loop"),
            ));
        }
        faults.extend(found.into_iter().map(|(rule, line, detail)| Fault {
            rule,
            path: own.path.clone(),
            line: Some(line),
            column: None,
            detail,
        }));
    }
    faults
}

/// The tables that depend on themselves, directly or through others, and those that need one.
fn in_a_loop<'a>(tables: &Tables<'a>) -> BTreeSet<&'a str> {
    let mut readers: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut waiting: BTreeMap<&str, usize> = BTreeMap::new();
    for (name, table) in tables {
        let read = table.reads().filter(|read| tables.contains_key(read));
        let mut count = 0;
        for read in read {
            readers.entry(read).or_default().push(name);
            count += 1;
        }
        waiting.insert(name, count);
    }
    let ready = waiting.iter().filter(|(_, count)| **count == 0);
    let mut ready: Vec<&str> = ready.map(|(name, _)| *name).collect();
    while let Some(name) = ready.pop() {
        waiting.remove(name);
        for reader in readers.remove(name).unwrap_or_default() {
            if let Some(count) = waiting.get_mut(reader) {
                *count -= 1;
                if *count == 0 {
                    ready.push(reader);
                }
            }
        }
    }
    waiting.into_keys().collect()
}

/// `T103` for each of `named`, that the field `field` names, that is no column of `own`.
fn missing<'n>(
    own: &Declaration,
    field: &str,
    line: usize,
    named: impl IntoIterator<Item = &'n String>,
    found: &mut Found,
) {
    for name in named {
        if own.column(name).is_none() {
            let columns = own.columns.iter().map(|column| column.name.as_str());
            let near = closest_name(name, columns);
            let detail = text!("project-pauta-no-column", field, column = name);
            found.push((Rule::T103, line, detail.suggesting(near)));
        }
    }
}

/// `T110`: names that only the case tells apart; `T115`: the Python code; `T108`: extensions
/// that are not declared; `T103`: the key.
fn own_names(own: &Declaration, found: &mut Found) {
    if let Some(code) = own.code_of(PYTHON) {
        let line = own.line_of(&["code", PYTHON]);
        let problems = script::problems(code).into_iter();
        found.extend(problems.map(|detail| (Rule::T115, line, detail)));
    }
    let columns = own.columns.iter().map(|it| (it.name.as_str(), it.line));
    let inputs = own.inputs.iter().map(|it| (it.local.as_str(), it.line));
    same_name(columns.collect(), "columns", found);
    same_name(inputs.collect(), "inputs", found);
    if own.history.is_none() {
        let line = own.line_of(&["key"]);
        missing(own, "key", line, own.key.iter().flatten(), found);
    }
    let extensions = own.document.get("extensions").map(Node::entries);
    for name in &own.requires {
        let mut declared = extensions.unwrap_or_default().iter();
        if !declared.any(|entry| entry.key == *name) {
            let detail = text!("project-pauta-no-extension", extension = name);
            found.push((Rule::T108, own.line_of(&["requires"]), detail));
        }
    }
}

/// `T110` for each of `named`, names with their lines, that is another in other case.
fn same_name(named: Vec<(&str, usize)>, field: &str, found: &mut Found) {
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    for (name, line) in named {
        if let Some(first) = seen.insert(comparable(name), name) {
            let detail = text!("project-pauta-same-name", field, name, first);
            found.push((Rule::T110, line, detail));
        }
    }
}

/// `T101`: an input that no declaration names.
fn inputs(own: &Declaration, tables: &Tables<'_>, found: &mut Found) {
    for input in &own.inputs {
        if !tables.contains_key(input.table.as_str()) {
            let near = closest_name(&input.table, tables.keys().copied());
            let (local, table) = (&input.local, &input.table);
            let schema = table.split('.').next().unwrap_or_default();
            let detail = match comparable(schema) == RAW {
                true => text!("project-pauta-no-declaration", input = local, table),
                false => text!("project-pauta-no-table", input = local, table),
            };
            found.push((Rule::T101, input.line, detail.suggesting(near)));
        }
    }
}

/// `T116`: a column named like a personal one of an input that does not say whether it is
/// personal too.
fn personal(own: &Declaration, tables: &Tables<'_>, found: &mut Found) {
    for input in &own.inputs {
        let Some(origin) = tables.get(input.table.as_str()) else {
            continue;
        };
        let marked = origin.columns.iter();
        let marked = marked.filter(|column| column.personal_data == Some(true));
        let marked: BTreeSet<String> = marked.map(|column| comparable(&column.name)).collect();
        for column in own.code_columns() {
            if column.personal_data.is_none() && marked.contains(&comparable(&column.name)) {
                let detail = text!(
                    "project-pauta-personal",
                    column = &column.name,
                    table = &input.table
                );
                found.push((Rule::T116, column.line, detail));
            }
        }
    }
}

/// `T103` to `T107` and `T114`: how the table and its inputs are separated into parts.
fn separated(own: &Declaration, parts: &Parts, tables: &Tables<'_>, found: &mut Found) {
    let line = own.line_of(&["parts"]);
    missing(
        own,
        "parts.by",
        own.line_of(&["parts", "by"]),
        &parts.by,
        found,
    );
    if own.inputs.iter().all(|input| input.part.is_none()) {
        found.push((Rule::T107, line, text!("project-pauta-no-part")));
    }
    if jiff::tz::TimeZone::get(&parts.timezone).is_err() {
        let detail = text!("project-pauta-timezone", zone = &parts.timezone);
        found.push((Rule::T114, own.line_of(&["parts", "timezone"]), detail));
    }
    if parts.every.is_some() {
        let first = parts.by.first().and_then(|name| own.column(name));
        if parts.by.len() != 1 || first.is_some_and(|column| !column.data_type.is_of_time()) {
            let line = own.line_of(&["parts", "every"]);
            found.push((Rule::T106, line, text!("project-pauta-every")));
        }
    }
    for input in &own.inputs {
        let origin = tables.get(input.table.as_str());
        if let (Some(part), Some(origin)) = (&input.part, origin) {
            input_parts(own, parts, (input, part), origin, found);
        }
    }
}

/// `T104`, `T105` and `T106` of one input, separated by the columns `part` of `origin`.
fn input_parts(
    own: &Declaration,
    parts: &Parts,
    (input, part): (&Input, &[String]),
    origin: &Declaration,
    found: &mut Found,
) {
    if part.len() != parts.by.len() {
        let detail = text!(
            "project-pauta-part-count",
            input = &input.local,
            its = part.len(),
            by = parts.by.len()
        );
        found.push((Rule::T105, input.line, detail));
        return;
    }
    for (theirs, ours) in part.iter().zip(&parts.by) {
        let Some(from) = origin.column(theirs) else {
            let detail = text!(
                "project-pauta-part-column",
                input = &input.local,
                column = theirs,
                table = &input.table
            );
            found.push((Rule::T104, input.line, detail));
            continue;
        };
        let Some(to) = own.column(ours) else {
            continue;
        };
        if !same_parts(&from.data_type, &to.data_type, parts.every.as_deref()) {
            let detail = text!(
                "project-pauta-part-type",
                input = &input.local,
                column = theirs,
                its = from.data_type.to_string(),
                by = ours,
                own = to.data_type.to_string()
            );
            found.push((Rule::T106, input.line, detail));
        }
    }
}

/// Whether a column of type `from` and one of type `to` separate the same parts of `every`.
fn same_parts(from: &DataType, to: &DataType, every: Option<&str>) -> bool {
    let equal = from == to && (every != Some("hour") || *from != DataType::Date);
    let by_time = !matches!(every, None | Some("hour"));
    equal || by_time && from.is_of_time() && to.is_of_time()
}

/// `T103` and `T112`: the columns of `history`.
fn history(own: &Declaration, found: &mut Found) {
    let Some(history) = &own.history else {
        return;
    };
    let line = own.line_of(&["history"]);
    let edges = [&history.valid_from, &history.valid_to];
    missing(own, "history", line, history.by.iter().chain(edges), found);
    if edges[0] == edges[1] || edges.iter().any(|edge| history.by.contains(edge)) {
        found.push((Rule::T112, line, text!("project-pauta-history-columns")));
    }
    let columns = own.columns.iter();
    for column in columns.filter(|column| edges.contains(&&column.name)) {
        if column.data_type != DataType::TimestampTz {
            let detail = text!("project-pauta-history-type", column = &column.name);
            found.push((Rule::T112, column.line, detail));
        }
        if column.required && column.name == history.valid_to {
            let detail = text!("project-pauta-history-required", column = &column.name);
            found.push((Rule::T112, column.line, detail));
        }
    }
}

/// `T113`: a column that identifies rows or parts has a type that can.
fn identifying(own: &Declaration, found: &mut Found) {
    let history = own.history.iter();
    let history = history.flat_map(|it| it.by.iter().chain([&it.valid_from]));
    let key = own.key.iter().flatten().filter(|_| own.history.is_none());
    let parts = own.parts.iter().flat_map(|parts| &parts.by);
    let named: BTreeSet<&String> = history.chain(key).chain(parts).collect();
    let columns = own
        .columns
        .iter()
        .filter(|column| named.contains(&column.name));
    for column in columns {
        if column.data_type.is_nested() {
            let detail = text!(
                "project-pauta-identifies",
                column = &column.name,
                kind = column.data_type.to_string()
            );
            found.push((Rule::T113, column.line, detail));
        }
    }
}

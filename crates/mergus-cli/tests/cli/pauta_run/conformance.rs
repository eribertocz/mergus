//! The `execute` cases of Pauta (`vendor/pauta/conformance/execute.yaml`) about its checks, its
//! examples, what it stores and what breaks who reads it, through the real binary: the whole project
//! runs at each step, and DuckDB alone reads its tables.

mod case;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use arrow::array::AsArray as _;
use mergus_ports::real::RealFileSystem;
use mergus_ports::{
    FileSystem, SqlText, quote_identifier, quote_integer, quote_literal, quote_qualified, sql,
};
use serde_json::{Map, Value};

use case::{entries, yaml};

use super::shop;
use crate::new_rows_run::in_shop;
use crate::support::{mergus, store_of, write};

/// The name in a project of Mergus of the table `name` of a case, whose own are in `r` and whose
/// external ones are in `t`.
#[cfg(test)]
fn named(name: &str) -> String {
    let (schema, name) = name.split_once('.').unwrap();
    format!("{}.{name}", if schema == "t" { "raw" } else { "gold" })
}

/// Writes the files of a case, or of a step, in `root`.
#[cfg(test)]
fn files(root: &Path, files: &Value) {
    for (path, text) in entries(files) {
        let (folder, name) = path.split_once('/').unwrap();
        let folder = if folder == "t" { "sources" } else { "models" };
        let path = root.join("code").join(folder).join(name);
        let Some(text) = text.as_str() else {
            RealFileSystem.remove_file(&path).unwrap();
            continue;
        };
        let mut text = text.to_owned();
        if name.ends_with(".yaml") {
            for (from, to) in [("t", "raw"), ("r", "gold")] {
                for before in ["name: ", ": ", "table: "] {
                    text = text.replace(&format!("{before}{from}."), &format!("{before}{to}."));
                }
            }
        }
        write(&path, &text);
    }
}

/// The type of DuckDB of each column of the declarations of external tables of `all`, by table.
#[cfg(test)]
fn external<'a>(all: impl Iterator<Item = &'a Value>) -> BTreeMap<String, Vec<(String, String)>> {
    let mut found = BTreeMap::new();
    for (path, text) in all.flat_map(entries) {
        let Some(text) = text.as_str().filter(|_| path.starts_with("t/")) else {
            continue;
        };
        let declaration = yaml(text);
        let columns = entries(&declaration["columns"]);
        let columns = columns.map(|(name, kind)| {
            let kind = kind["type"].as_str().or(kind.as_str());
            let kind = match kind.unwrap() {
                "string" => "VARCHAR",
                "int64" => "BIGINT",
                "timestamptz" => "TIMESTAMPTZ",
                other => other,
            };
            (name.clone(), kind.to_owned())
        });
        // What the connection has is what the first declaration says.
        let name = declaration["name"].as_str().unwrap().to_owned();
        found.entry(name).or_insert_with(|| columns.collect());
    }
    found
}

/// Puts the rows `data` of a step in the connection of `root`, and the new tables in what it loads.
#[cfg(test)]
fn give(
    root: &Path,
    data: &Value,
    columns: &BTreeMap<String, Vec<(String, String)>>,
    loaded: &mut BTreeSet<String>,
) {
    let mut first = BTreeSet::new();
    let of_connection = |(table, _): &(&String, &Value)| table.starts_with("t.");
    for (table, rows) in entries(data).filter(of_connection) {
        let name = table.split_once('.').unwrap().1;
        let is_new = loaded.insert(name.to_owned());
        // A table of a connection comes to raw with its first row, so one that begins empty has a
        // row before.
        if fill(
            root,
            name,
            &columns[table],
            rows.as_array().unwrap(),
            is_new,
        ) {
            first.insert(name);
        }
    }
    let tables: String = loaded
        .iter()
        .map(|name| format!("[tables.\"{name}\"]\n\n"))
        .collect();
    // A case reads the personal values that it marks.
    let personal = loaded.iter().filter(|name| *name == "people");
    let personal: String = personal
        .map(|name| {
            format!("[pii]\n\"{name}.email\" = {{ allow = true, reason = \"of the case\" }}\n")
        })
        .collect();
    super::source(root, "shop", &(tables + &personal));
    for name in first {
        let (_, code, stderr) = mergus(root, &["load", &format!("raw.{name}"), "--json"]);
        assert_eq!(code, Some(0), "{stderr}");
        let table = quote_identifier(name);
        in_shop(root, &[sql!("DELETE FROM {table}", table)]);
    }
    for (table, rows) in entries(data).filter(|it| !of_connection(it)) {
        a_person_makes(root, &named(table), rows);
    }
}

/// Makes the table `name` of the connection of `root` with `columns` and `rows`; when it `is_new` and
/// has none, with an empty one, and then it says so.
#[cfg(test)]
fn fill(
    root: &Path,
    name: &str,
    columns: &[(String, String)],
    rows: &[Value],
    is_new: bool,
) -> bool {
    let table = quote_identifier(name);
    let declared = columns.iter().map(|(name, kind)| {
        let (name, kind) = (quote_identifier(name), SqlText::external(kind));
        sql!("{name} {kind}", name, kind)
    });
    let declared = SqlText::join(declared, &sql!(", "));
    let mut statements = vec![sql!(
        "CREATE OR REPLACE TABLE {table} ({declared})",
        table = &table,
        declared
    )];
    let empty = [Value::Object(Map::new())];
    let is_empty = is_new && rows.is_empty();
    for row in if is_empty { &empty[..] } else { rows } {
        let cells = columns.iter().map(|(name, _)| match &row[name] {
            Value::String(text) => quote_literal(text),
            Value::Null => sql!("NULL"),
            value => SqlText::external(value.to_string()),
        });
        let cells = SqlText::join(cells, &sql!(", "));
        statements.push(sql!(
            "INSERT INTO {table} VALUES ({cells})",
            table = &table,
            cells
        ));
    }
    in_shop(root, &statements);
    is_empty
}

/// Makes `table`, with the one column of the one row of `rows`, in the store of `root`, as a person
/// does without Mergus.
#[cfg(test)]
fn a_person_makes(root: &Path, table: &str, rows: &Value) {
    let (_, code, stderr) = mergus(root, &["load", "--json"]);
    assert_eq!(code, Some(0), "{stderr}");
    let (mut session, alias) = store_of(root);
    let (schema, name) = table.split_once('.').unwrap();
    let (column, value) = entries(&rows[0]).next().unwrap();
    let schema = quote_qualified(&[&alias, schema]);
    let (name, column) = (quote_identifier(name), quote_identifier(column));
    let value = quote_integer(usize::try_from(value.as_u64().unwrap()).unwrap());
    for made in [
        sql!("CREATE SCHEMA IF NOT EXISTS {schema}", schema = &schema),
        sql!(
            "CREATE TABLE {schema}.{name} AS SELECT CAST({value} AS BIGINT) AS {column}",
            schema = &schema,
            name,
            value,
            column
        ),
    ] {
        session.execute(&made, &[]).unwrap();
    }
}

/// The table of `tables`, each with its declaration, that the diagnostic `event` is about: the one
/// whose file, whose code or whose name it says.
#[cfg(test)]
fn about(event: &Value, tables: &BTreeMap<String, String>) -> String {
    let file = event["location"]["file"].as_str().unwrap_or_default();
    let message = event["message"].as_str().unwrap();
    let file = Path::new(file).file_name().unwrap_or_default();
    let file = file.to_str().unwrap();
    let found = tables.iter().find(|(table, declaration)| {
        let (_, name) = table.split_once('.').unwrap();
        let own = named(table);
        file == format!("{name}.model.yaml")
            || !file.is_empty() && declaration.contains(&format!(": {file}"))
            || [
                format!("`{own}`"),
                format!("/{name}.sql`"),
                format!(" {own}: "),
            ]
            .iter()
            .any(|it| message.contains(it))
    });
    found.map_or_else(|| event.to_string(), |(table, _)| table.clone())
}

/// The rows of `columns` that the store of `root` has of `table`, which DuckDB alone reads, each as
/// JSON; what it says when it has none.
#[cfg(test)]
fn published(root: &Path, table: &str, columns: &BTreeSet<&String>) -> Vec<Value> {
    let (mut session, alias) = store_of(root);
    let (schema, name) = table.split_once('.').unwrap();
    let of = quote_qualified(&[&alias, schema, name]);
    let cells = columns.iter().map(|column| {
        let column = quote_identifier(column);
        sql!("to_json({column})", column)
    });
    // A case of an empty table names no column.
    let cells = match columns.is_empty() {
        true => sql!("to_json('a row')"),
        false => SqlText::join(cells, &sql!(", ")),
    };
    let query = sql!(
        "SELECT CAST(to_json([{cells}]) AS VARCHAR) FROM {of}",
        cells,
        of
    );
    let batches = match session.query_arrow(&query, &[]) {
        Ok(batches) => batches,
        Err(error) => return vec![Value::String(error.to_string())],
    };
    let rows = batches
        .iter()
        .flat_map(|batch| batch.column(0).as_string::<i32>());
    rows.map(|row| serde_json::from_str(row.unwrap()).unwrap())
        .collect()
}

/// Runs the steps of `case` and says what each one was not.
#[cfg(test)]
fn run(root: &Path, common: &Value, case: &Value) -> Vec<String> {
    files(root, common);
    files(root, &case["files"]);
    let steps = case["steps"].as_array().unwrap();
    let every = [common, &case["files"]].into_iter();
    let columns = external(every.chain(steps.iter().map(|step| &step["files"])));
    let mut tables: BTreeMap<String, String> = BTreeMap::new();
    let declared = [common, &case["files"]].into_iter().flat_map(entries);
    for (_, text) in declared.filter(|(path, _)| path.ends_with(".yaml")) {
        let text = text.as_str().unwrap();
        let name = yaml(text)["name"].as_str().unwrap().to_owned();
        tables.insert(name, text.to_owned());
    }
    let (mut loaded, mut wrong) = (BTreeSet::new(), Vec::new());
    for (at, step) in steps.iter().enumerate() {
        files(root, &step["files"]);
        give(root, &step["data"], &columns, &mut loaded);
        let accepted: Vec<String> = tables.keys().map(|table| named(table)).collect();
        let accepted = accepted.iter().filter(|table| table.starts_with("gold."));
        let mut args = vec!["run", "--json"];
        if step["accept"] == true {
            args.extend(accepted.flat_map(|table| ["--accept", table.as_str()]));
        }
        let (events, _, stderr) = mergus(root, &args);
        let told = told_wrong(step, &tables, &events, &stderr).into_iter();
        let told = told.chain(tables_wrong(root, step));
        wrong.extend(told.map(|it| format!("step {at}: {it}")));
    }
    wrong
}

/// What `events` and `stderr` say that `step` does not: its errors, its warnings and the values that
/// no message shows.
#[cfg(test)]
fn told_wrong(
    step: &Value,
    tables: &BTreeMap<String, String>,
    events: &[Value],
    stderr: &str,
) -> Vec<String> {
    let mut wrong = Vec::new();
    let diagnostics = || events.iter().filter(|event| event["type"] == "diagnostic");
    let said = diagnostics().filter(|event| event["severity"] == "error");
    let said = said.filter_map(|event| {
        let rule = event["rule"].as_str()?;
        Some((about(event, tables), rule.to_owned()))
    });
    let said: BTreeSet<(String, String)> = said.collect();
    let errors: BTreeSet<(String, String)> = entries(&step["errors"])
        .map(|(table, rule)| (table.clone(), rule.as_str().unwrap().to_owned()))
        .collect();
    if said != errors {
        let told: Vec<String> = diagnostics().map(Value::to_string).collect();
        wrong.push(format!("not {errors:?}: {told:#?}"));
    }
    if let Some(warnings) = step["warnings"].as_array() {
        let warnings: BTreeSet<&str> = warnings.iter().map(|it| it.as_str().unwrap()).collect();
        let warned = events
            .iter()
            .filter(|event| event["type"] == "quality_result" && event["status"] == "warned");
        let warned = warned.map(|event| event["model"].as_str().unwrap());
        let warned: BTreeSet<&str> = warned.collect();
        let own = tables
            .keys()
            .filter(|table| warned.contains(&*named(table)));
        let own: BTreeSet<&str> = own.map(String::as_str).collect();
        if own != warnings {
            wrong.push(format!("warns of {own:?}, not {warnings:?}"));
        }
    }
    for hidden in step["hidden"].as_array().into_iter().flatten() {
        let hidden = hidden.as_str().unwrap();
        if stderr.contains(hidden) || events.iter().any(|it| it.to_string().contains(hidden)) {
            wrong.push(format!("it shows {hidden}"));
        }
    }
    wrong
}

/// The tables of the store of `root` that have other rows than `step` says.
#[cfg(test)]
fn tables_wrong(root: &Path, step: &Value) -> Vec<String> {
    let mut wrong = Vec::new();
    for (table, rows) in entries(&step["tables"]) {
        let rows = rows.as_array().unwrap();
        let columns: BTreeSet<&String> = rows.iter().flat_map(entries).map(|it| it.0).collect();
        let cells = |row: &Value| columns.iter().map(|it| row[it.as_str()].clone()).collect();
        let mut rows: Vec<Value> = rows.iter().map(cells).collect();
        let mut held = published(root, &named(table), &columns);
        for rows in [&mut rows, &mut held] {
            rows.sort_by_key(Value::to_string);
        }
        if held != rows {
            wrong.push(format!("{table} has {held:?}, not {rows:?}"));
        }
    }
    wrong
}

#[test]
fn mg_req_0600_1_the_cases_that_are_checked_by_running() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pauta/conformance/execute.yaml");
    let text = String::from_utf8(RealFileSystem.read(&path).unwrap()).unwrap();
    let all = yaml(&text);
    let cases = all["cases"].as_array().unwrap().iter();
    // Those of the other levels wait for `parts` and `history`.
    let about = |case: &Value| {
        let text = case.to_string();
        let own = ["checks:", "examples:", "stored:", "key:", "\"accept\""];
        let here = case
            .get("engines")
            .is_none_or(|it| it.to_string().contains("duckdb"));
        here && case["level"] == "core" && own.iter().any(|it| text.contains(it))
    };
    let cases: Vec<&Value> = cases.filter(|case| about(case)).collect();
    let try_case = |at: usize| {
        let root = shop(&format!("pauta-case-{at}"), "", &[])?;
        let name = cases[at]["name"].as_str().unwrap();
        let found = run(&root, &all["common"], cases[at]).into_iter();
        Some(found.map(|it| format!("{name}: {it}")).collect::<Vec<_>>())
    };
    let next = AtomicUsize::new(0);
    let worker = || {
        let mut wrong = Vec::new();
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            if at >= cases.len() {
                return wrong;
            }
            wrong.extend(try_case(at).unwrap_or_default());
        }
    };
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..4).map(|_| scope.spawn(worker)).collect();
        let done = workers.into_iter();
        done.flat_map(|worker| worker.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

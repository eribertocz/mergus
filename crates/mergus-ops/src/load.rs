//! Loading a journal into the ops tables (MG-REQ-1102.3, MG-REQ-1102.4).

use mergus_ports::SqlValue;
use mergus_ports::quote_identifier;
use serde_json::{Map, Value, json};

use crate::error::OpsError;
use crate::journal::LineKind;
use crate::store::OpsStore;
use crate::tables::{ALERTS, Column, INCIDENTS, RUNS, TABLES, Table, qualified};

/// The lines of one journal, read back.
#[derive(Clone, Debug, PartialEq)]
pub struct JournalLines {
    /// The path of the journal, as shown in errors.
    pub path: String,
    /// The run of the journal.
    pub run_id: String,
    /// Its lines, in order.
    pub lines: Vec<(LineKind, Value)>,
}

impl JournalLines {
    /// Reads the text of the journal at `path`.
    ///
    /// A last line with no ending newline that is not JSON was torn by a crash in the middle
    /// of its write, and is ignored (MG-REQ-1102.4).
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::Journal`] when a line is not a JSON object
    /// `{"kind": <kind>, "data": <object>}` of a known kind, when its run is not that of the
    /// first line, or when no line names a run.
    pub fn parse(path: &str, text: &str) -> Result<Self, OpsError> {
        let invalid = |line: usize, reason: &str| OpsError::Journal {
            path: path.to_owned(),
            line,
            reason: reason.to_owned(),
        };
        let mut lines = Vec::new();
        let mut run_id: Option<String> = None;
        let torn = (!text.ends_with('\n')).then(|| text.lines().count());
        for (number, line) in (1..).zip(text.lines()) {
            if line.trim().is_empty() {
                continue;
            }
            let value: Value = match serde_json::from_str(line) {
                Ok(value) => value,
                Err(_) if torn == Some(number) => break,
                Err(error) => return Err(invalid(number, &error.to_string())),
            };
            let kind = value
                .get("kind")
                .and_then(Value::as_str)
                .and_then(LineKind::parse)
                .ok_or_else(|| invalid(number, "its `kind` is not a known kind"))?;
            let data = value
                .get("data")
                .filter(|data| data.is_object())
                .ok_or_else(|| invalid(number, "its `data` is not an object"))?;
            let run = data
                .get("run_id")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid(number, "its `data` has no `run_id`"))?;
            match &run_id {
                Some(first) if first != run => {
                    return Err(invalid(
                        number,
                        "its `run_id` is not the run of the journal",
                    ));
                }
                Some(_) => {}
                None => run_id = Some(run.to_owned()),
            }
            lines.push((kind, data.clone()));
        }
        let run_id = run_id.ok_or_else(|| invalid(1, "the journal names no run"))?;
        Ok(Self {
            path: path.to_owned(),
            run_id,
            lines,
        })
    }

    /// The events of type `kind`, in order.
    fn events<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a Value> {
        self.lines
            .iter()
            .filter(move |(line, data)| *line == LineKind::Event && data["type"] == kind)
            .map(|(_, data)| data)
    }

    /// The `ops.runs` row of the run, from its `run_started` and `run_finished` events, and
    /// the manifest of its `published` event; `status` `crashed` and a null `exit_code`
    /// without `run_finished` (MG-REQ-1102.3, MG-REQ-1102.4).
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::Journal`] when the journal has no `run_started`.
    pub fn runs_row(&self) -> Result<Value, OpsError> {
        let started = self
            .events("run_started")
            .next()
            .ok_or_else(|| OpsError::Journal {
                path: self.path.clone(),
                line: 1,
                reason: "the journal has no `run_started` event".to_owned(),
            })?;
        let finished = self.events("run_finished").last();
        let manifest = self
            .events("published")
            .last()
            .map(|event| &event["manifest_id"]);
        let member = |event: Option<&Value>, key: &str| {
            event
                .and_then(|event| event.get(key))
                .cloned()
                .unwrap_or(Value::Null)
        };
        let mut row = Map::new();
        row.insert("run_id".to_owned(), json!(self.run_id));
        row.insert("command".to_owned(), member(Some(started), "command"));
        row.insert(
            "environment".to_owned(),
            member(Some(started), "environment"),
        );
        row.insert(
            "actor_id".to_owned(),
            started["actor"].get("id").cloned().unwrap_or(Value::Null),
        );
        row.insert(
            "actor_kind".to_owned(),
            started["actor"].get("kind").cloned().unwrap_or(Value::Null),
        );
        row.insert("started_at".to_owned(), member(Some(started), "timestamp"));
        row.insert("finished_at".to_owned(), member(finished, "timestamp"));
        row.insert("duration_ms".to_owned(), member(finished, "duration_ms"));
        let status = finished.map_or_else(|| json!("crashed"), |event| event["status"].clone());
        row.insert("status".to_owned(), status);
        row.insert("exit_code".to_owned(), member(finished, "exit_code"));
        row.insert(
            "manifest_id".to_owned(),
            manifest.cloned().unwrap_or(Value::Null),
        );
        Ok(Value::Object(row))
    }

    /// The ops tables loading the journal writes: `ops.runs` and the table of each kind of
    /// row it holds, in the order of the contract.
    #[must_use]
    pub fn tables(&self) -> Vec<String> {
        TABLES
            .iter()
            .filter(|table| {
                table.name == RUNS.name
                    || self
                        .lines
                        .iter()
                        .any(|(kind, _)| kind.table().is_some_and(|of| of.name == table.name))
            })
            .map(|table| format!("ops.{}", table.name))
            .collect()
    }
}

/// Writes the rows of `journal` into `store`, replacing every row of its run already there
/// (MG-REQ-1102.4). The rows of `ops.alerts` and `ops.incidents` a check of alerts wrote for
/// the run are not the journal's (MG-REQ-1124.5): only those of its own lines are replaced.
/// The caller holds the transaction.
///
/// # Errors
///
/// Fails with [`OpsError::Journal`] when a row lacks a column or holds a value of the wrong
/// type, and with [`OpsError::Database`] when a statement fails.
pub(crate) fn insert(store: &mut OpsStore, journal: &JournalLines) -> Result<(), OpsError> {
    let run = [SqlValue::Text(journal.run_id.clone())];
    for table in TABLES.iter().filter(|table| table.has_run_id()) {
        let name = qualified(table);
        match keyed(table) {
            Some(key) => {
                for (kind, data) in &journal.lines {
                    let id = data.get(key).and_then(Value::as_str);
                    if let (Some(id), true) = (id, kind.table() == Some(table)) {
                        let key = quote_identifier(key);
                        // sql: identifiers quoted by quote_identifier
                        let sql = format!("DELETE FROM {name} WHERE {key} = ?");
                        store.execute(&sql, &[SqlValue::Text(id.to_owned())])?;
                    }
                }
            }
            None => {
                // sql: identifiers quoted by quote_identifier
                store.execute(&format!("DELETE FROM {name} WHERE run_id = ?"), &run)?;
            }
        }
    }
    insert_row(store, journal, &RUNS, &journal.runs_row()?)?;
    for (kind, data) in &journal.lines {
        if let Some(table) = kind.table() {
            insert_row(store, journal, table, data)?;
        }
    }
    Ok(())
}

/// The key of the rows of `table` a journal replaces one by one: those of `ops.alerts` and
/// `ops.incidents`.
fn keyed(table: &Table) -> Option<&'static str> {
    if *table == ALERTS {
        Some("alert_id")
    } else if *table == INCIDENTS {
        Some("incident_id")
    } else {
        None
    }
}

/// Inserts `data`, whose members are named as the columns of `table`.
fn insert_row(
    store: &mut OpsStore,
    journal: &JournalLines,
    table: &Table,
    data: &Value,
) -> Result<(), OpsError> {
    let invalid = |reason: String| OpsError::Journal {
        path: journal.path.clone(),
        line: 0,
        reason,
    };
    if data
        .get("run_id")
        .is_some_and(|run| run != journal.run_id.as_str())
    {
        return Err(invalid(format!(
            "a row of `ops.{}` names another run",
            table.name
        )));
    }
    let mut params = Vec::with_capacity(table.columns.len());
    for column in table.columns {
        let value = data.get(column.name).unwrap_or(&Value::Null);
        let bound = bind(value, column).ok_or_else(|| {
            invalid(format!(
                "a row of `ops.{}` has no valid `{}`",
                table.name, column.name
            ))
        })?;
        params.push(bound);
    }
    store.execute(&insert_statement(table), &params).map(|_| ())
}

/// `value` bound for `column`, or `None` when it does not fit the column.
fn bind(value: &Value, column: &Column) -> Option<SqlValue> {
    match (value, column.kind) {
        (Value::Null, _) if column.nullable => Some(SqlValue::Null),
        (Value::Number(number), "BIGINT" | "INTEGER") => number.as_i64().map(SqlValue::Integer),
        (Value::Number(number), "DOUBLE") => number.as_f64().map(SqlValue::Double),
        (Value::String(text), "VARCHAR" | "TIMESTAMP" | "DATE") => {
            Some(SqlValue::Text(text.clone()))
        }
        (value, "JSON") if !value.is_null() => Some(SqlValue::Text(value.to_string())),
        _ => None,
    }
}

/// The `INSERT` of one row of `table`, each parameter cast to its column type.
fn insert_statement(table: &Table) -> String {
    let columns = table
        .columns
        .iter()
        .map(|column| quote_identifier(column.name))
        .collect::<Vec<_>>()
        .join(", ");
    let values = table
        .columns
        .iter()
        .map(|column| format!("CAST(? AS {})", column.sql_type()))
        .collect::<Vec<_>>()
        .join(", ");
    let name = qualified(table);
    // sql: identifiers quoted by quote_identifier
    format!("INSERT INTO {name} ({columns}) VALUES ({values})")
}

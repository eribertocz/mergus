//! Loading a journal into the tables of operations (MG-REQ-1102.3, MG-REQ-1102.4).

use mergus_contracts::{Text, text};
use mergus_ports::{SqlText, SqlValue, quote_identifier, sql};
use serde_json::{Map, Value, json};

use crate::error::OpsError;
use crate::journal::{LineKind, line_text};
use crate::store::OpsStore;
use crate::tables::{ALERTS, Column, ColumnKind, INCIDENTS, JOURNAL, REPORTS, RUNS, TABLES, Table};

/// The lines of one journal, read back.
#[derive(Clone, Debug, PartialEq)]
pub struct JournalLines {
    /// The path of the journal, as shown in errors.
    pub path: String,
    /// The run of the journal.
    pub run_id: String,
    /// Its lines, in order.
    pub lines: Vec<(LineKind, Value)>,
    /// The text of each line, for the table `journal` (MG-REQ-0536.2).
    texts: Vec<String>,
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
        let invalid = |line: usize, reason: Text| OpsError::Journal {
            path: path.to_owned(),
            line,
            reason,
        };
        let (mut lines, mut texts) = (Vec::new(), Vec::new());
        let mut run_id: Option<String> = None;
        let torn = (!text.ends_with('\n')).then(|| text.lines().count());
        for (number, line) in (1..).zip(text.lines()) {
            if line.trim().is_empty() {
                continue;
            }
            let value: Value = match serde_json::from_str(line) {
                Ok(value) => value,
                Err(_) if torn == Some(number) => break,
                Err(error) => return Err(invalid(number, Text::verbatim(error.to_string()))),
            };
            let kind = value
                .get("kind")
                .and_then(Value::as_str)
                .and_then(LineKind::parse)
                .ok_or_else(|| invalid(number, text!("ops-unknown-kind")))?;
            let data = value
                .get("data")
                .filter(|data| data.is_object())
                .ok_or_else(|| invalid(number, text!("ops-data-not-an-object")))?;
            let run = data
                .get("run_id")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid(number, text!("ops-no-run-id")))?;
            match &run_id {
                Some(first) if first != run => {
                    return Err(invalid(number, text!("ops-other-run")));
                }
                Some(_) => {}
                None => run_id = Some(run.to_owned()),
            }
            lines.push((kind, data.clone()));
            texts.push(line.to_owned());
        }
        let run_id = run_id.ok_or_else(|| invalid(1, text!("ops-no-run")))?;
        Ok(Self {
            path: path.to_owned(),
            run_id,
            lines,
            texts,
        })
    }

    /// The events of type `kind`, in order.
    fn events<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a Value> {
        self.lines
            .iter()
            .filter(move |(line, data)| *line == LineKind::Event && data["type"] == kind)
            .map(|(_, data)| data)
    }

    /// Adds a line of `kind` that the journal gets next.
    pub(crate) fn push(&mut self, kind: LineKind, data: &Value) {
        self.lines.push((kind, data.clone()));
        self.texts.push(line_text(kind, data));
    }

    /// The environment of the run, of its `run_started` event; empty without one.
    pub(crate) fn environment(&self) -> String {
        let started = self.events("run_started").next();
        let environment = started.and_then(|event| event["environment"].as_str());
        environment.unwrap_or_default().to_owned()
    }

    /// The `runs` row of the run, from its `run_started` and `run_finished` events, and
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
                reason: text!("ops-no-run-started"),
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

    /// The tables of operations loading the journal writes: `runs` and the table of each kind of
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
            .map(|table| format!("operations.{}", table.name))
            .collect()
    }
}

/// Writes the rows of `journal` into `store`, replacing every row of its run already there
/// (MG-REQ-1102.4). The rows of `alerts` and `incidents` a check of alerts wrote for
/// the run are not the journal's (MG-REQ-1124.5): only those of its own lines are replaced.
/// The caller holds the transaction.
///
/// # Errors
///
/// Fails with [`OpsError::Journal`] when a row lacks a column or holds a value of the wrong
/// type, and with [`OpsError::Database`] when a statement fails.
pub(crate) fn insert(store: &mut OpsStore, journal: &JournalLines) -> Result<(), OpsError> {
    let run = [SqlValue::Text(journal.run_id.clone())];
    // The report of the run is written after its journal, which never replaces it.
    let replaced = TABLES
        .iter()
        .filter(|table| table.has_run_id() && **table != REPORTS);
    for table in replaced {
        let name = store.table(table);
        match keyed(table) {
            Some(key) => {
                for (kind, data) in &journal.lines {
                    let id = data.get(key).and_then(Value::as_str);
                    if let (Some(id), true) = (id, kind.table() == Some(table)) {
                        let key = quote_identifier(key);
                        let sql = sql!("DELETE FROM {name} WHERE {key} = ?", name, key);
                        store.execute(&sql, &[SqlValue::Text(id.to_owned())])?;
                    }
                }
            }
            None => {
                store.execute(&sql!("DELETE FROM {name} WHERE run_id = ?", name), &run)?;
            }
        }
    }
    insert_row(store, journal, &RUNS, &journal.runs_row()?)?;
    for (kind, data) in &journal.lines {
        if let Some(table) = kind.table() {
            insert_row(store, journal, table, data)?;
        }
    }
    insert_lines(store, journal)
}

/// Writes the lines of `journal`, as they are, into the table `journal`, without the rows of a
/// table of the company (MG-REQ-0536.3).
fn insert_lines(store: &mut OpsStore, journal: &JournalLines) -> Result<(), OpsError> {
    let (numbers, lines): (Vec<_>, Vec<_>) = (1_i64..)
        .zip(journal.lines.iter().zip(&journal.texts))
        .filter(|(_, ((kind, _), _))| *kind != LineKind::FailingRow)
        .map(|(number, (_, text))| (SqlValue::Integer(number), SqlValue::Text(text.clone())))
        .unzip();
    let insert = sql!(
        "INSERT INTO {journal} SELECT ?, unnest(CAST(? AS BIGINT[])), unnest(CAST(? AS VARCHAR[]))",
        journal = store.table(&JOURNAL)
    );
    let run = SqlValue::Text(journal.run_id.clone());
    let rows = [run, SqlValue::List(numbers), SqlValue::List(lines)];
    store.execute(&insert, &rows).map(|_| ())
}

/// The key of the rows of `table` a journal replaces one by one: those of `alerts` and
/// `incidents`.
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
    let invalid = |reason: Text| OpsError::Journal {
        path: journal.path.clone(),
        line: 0,
        reason,
    };
    if data
        .get("run_id")
        .is_some_and(|run| run != journal.run_id.as_str())
    {
        return Err(invalid(text!("ops-row-of-other-run", table = &table.name)));
    }
    let mut params = Vec::with_capacity(table.columns.len());
    for column in table.columns {
        let value = data.get(column.name).unwrap_or(&Value::Null);
        let bound = bind(value, column).ok_or_else(|| {
            invalid(text!(
                "ops-row-not-valid",
                table = &table.name,
                column = &column.name
            ))
        })?;
        params.push(bound);
    }
    let insert = insert_statement(store, table);
    store.execute(&insert, &params).map(|_| ())
}

/// `value` bound for `column`, or `None` when it does not fit the column.
fn bind(value: &Value, column: &Column) -> Option<SqlValue> {
    match (value, column.kind) {
        (Value::Null, _) if column.nullable => Some(SqlValue::Null),
        (Value::Number(number), ColumnKind::BigInt | ColumnKind::Integer) => {
            number.as_i64().map(SqlValue::Integer)
        }
        (Value::Number(number), ColumnKind::Double) => number.as_f64().map(SqlValue::Double),
        (Value::String(text), ColumnKind::Varchar | ColumnKind::Timestamp | ColumnKind::Date) => {
            Some(SqlValue::Text(text.clone()))
        }
        (value, ColumnKind::Json) if !value.is_null() => Some(SqlValue::Text(value.to_string())),
        _ => None,
    }
}

/// The `INSERT` of one row of `table`, each parameter cast to its column type.
fn insert_statement(store: &OpsStore, table: &Table) -> SqlText {
    let columns = table
        .columns
        .iter()
        .map(|column| quote_identifier(column.name));
    let values = table
        .columns
        .iter()
        .map(|column| sql!("CAST(? AS {kind})", kind = column.kind.sql_type()));
    let name = store.table(table);
    sql!(
        "INSERT INTO {name} ({columns}) VALUES ({values})",
        name,
        columns = SqlText::join(columns, &sql!(", ")),
        values = SqlText::join(values, &sql!(", "))
    )
}

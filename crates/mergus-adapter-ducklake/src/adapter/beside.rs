//! What a publication leaves in the store beside its tables, in their transaction (MG-REQ-0906): the
//! row of `mergus.stored` of each result (MG-REQ-0531.1), and `mergus.publication`, which says what
//! its manifest and its documents are until they are written (MG-REQ-0906.4).

use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter::{AdapterError, VersionRef};
use mergus_ports::{DatabaseConnection, SqlText, SqlValue};

use super::DuckLakeAdapter;
use super::staged::has_table;
use crate::error::port;
use crate::intermediate::{bound, text_column};
use crate::snapshots::int_column;
use crate::{DuckLakeError, StoredRow, sql};

/// What a commit leaves beside the tables it writes.
#[derive(Clone, Debug, Default)]
pub struct Beside {
    /// The rows of the results among the tables written, whose tables get the columns of the
    /// result.
    pub stored: Vec<StoredRow>,
    /// Whether it replaces a stored intermediate that another environment wrote; without it such a
    /// table is left as it is, with its row (MG-REQ-0531.3).
    pub replaces_others: bool,
    /// The results that are computed each time they are read: each is a view, and the rows written
    /// to a table of its name are left out.
    pub views: Vec<StoreView>,
    /// The names that go away: the store has the rows of none of these models any more, so each would
    /// give those of a former result. A view of a person with one of them stays.
    pub gone: BTreeSet<String>,
    /// The names that the commit takes although a table or a view of a person has them, because a
    /// person accepted it (MG-REQ-0668).
    pub takes: BTreeSet<String>,
    /// The publication it is; `None` for a commit that publishes nothing.
    pub publication: Option<Publication>,
}

/// A view of the store, for a model whose rows it does not keep (MG-REQ-0640.2). Its query names the
/// tables of the store with their schema and without the store, which each reader attaches under its
/// own name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreView {
    /// The name of the view, with its schema.
    pub table: String,
    /// Its query.
    pub query: SqlText,
    /// The tables that the query names.
    pub reads: BTreeSet<String>,
}

/// One publication, as `mergus.publication` keeps it: one row for each environment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Publication {
    /// The environment.
    pub environment: String,
    /// The identifier of its manifest.
    pub manifest_id: String,
    /// What is written after the commit, about [`VersionRef::next`].
    pub document: String,
    /// The manifest that the row named when the run began, `None` without a row. When another
    /// publication took its place the commit fails with [`DuckLakeError::Overtaken`].
    pub after: Option<String>,
}

/// The last publication of an environment that the store holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    /// The identifier of its manifest.
    pub manifest_id: String,
    /// What is written after its commit, about [`VersionRef::next`].
    pub document: String,
    /// The version it committed.
    pub version: VersionRef,
}

impl Beside {
    /// Whether `table` is a result that the commit stores.
    pub(super) fn has(&self, table: &str) -> bool {
        self.stored.iter().any(|stored| stored.table() == table)
    }

    /// Whether `table` is a view that the commit makes.
    pub(super) fn computes(&self, table: &str) -> bool {
        self.views.iter().any(|view| view.table == table)
    }

    /// Writes what it is in the catalog `alias`, inside the open transaction of `connection`, and
    /// returns the tables that are of another environment, which the commit leaves as they are.
    pub(super) fn enter(
        &self,
        connection: &mut dyn DatabaseConnection,
        alias: &str,
    ) -> Result<BTreeSet<String>, AdapterError> {
        let mut others = BTreeSet::new();
        if !self.stored.is_empty() {
            for statement in sql::create_stored(alias) {
                run(connection, &statement, &[])?;
            }
            let owners = if self.replaces_others {
                BTreeMap::new()
            } else {
                owners(connection, alias)?
            };
            let mut kept = Vec::new();
            for row in &self.stored {
                let table = row.table();
                let owner = owners.get(&row.physical);
                // Those of gold have names of their own (MG-REQ-1202.2).
                let owner = owner.filter(|_| table.starts_with(sql::INTERMEDIATE));
                if owner.is_some_and(|owner| *owner != row.environment) {
                    others.insert(table);
                    continue;
                }
                kept.push(row);
            }
            write_rows(connection, alias, &kept)?;
        }
        if let Some(publication) = &self.publication {
            publication.enter(connection, alias)?;
        }
        Ok(others)
    }
}

impl Publication {
    /// Writes its row in the catalog `alias`, inside the open transaction of `connection`.
    fn enter(
        &self,
        connection: &mut dyn DatabaseConnection,
        alias: &str,
    ) -> Result<(), AdapterError> {
        for statement in sql::create_publication(alias) {
            run(connection, &statement, &[])?;
        }
        let held = left(connection, alias, &self.environment)?;
        if held.map(|held| held.manifest_id) != self.after {
            return Err(DuckLakeError::Overtaken.into());
        }
        let [environment, manifest_id, document] =
            [&self.environment, &self.manifest_id, &self.document]
                .map(|text| SqlValue::Text(text.clone()));
        let of_environment = std::slice::from_ref(&environment);
        run(connection, &sql::delete_publication(alias), of_environment)?;
        let row = [environment, manifest_id, document];
        run(connection, &sql::insert_publication(alias), &row)
    }
}

/// The environment of each row of `mergus.stored`, by its table.
fn owners(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
) -> Result<BTreeMap<String, String>, AdapterError> {
    let query = sql::stored_environments(alias);
    let batches = connection.query_arrow(&query, &[]).map_err(port)?;
    let tables = text_column(&batches, 0, &query)?;
    Ok(tables
        .into_iter()
        .zip(text_column(&batches, 1, &query)?)
        .collect())
}

/// Puts each of `rows` in the place of that of its table, all at once.
fn write_rows(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
    rows: &[&StoredRow],
) -> Result<(), AdapterError> {
    if rows.is_empty() {
        return Ok(());
    }
    let text = |text: &String| SqlValue::Text(text.clone());
    let tables: Vec<SqlValue> = rows.iter().map(|row| text(&row.physical)).collect();
    run(connection, &sql::delete_stored(alias, rows.len()), &tables)?;
    let values = rows.iter().flat_map(|row| {
        [
            text(&row.physical),
            text(&row.model),
            text(&row.fingerprint),
            text(&row.environment),
            bound(row.written_at),
            text(&row.shape),
        ]
    });
    let values: Vec<SqlValue> = values.collect();
    run(connection, &sql::insert_stored(alias, rows.len()), &values)
}

/// The publication of `environment` that the catalog `alias` holds, `None` without one.
fn left(
    connection: &mut dyn DatabaseConnection,
    alias: &str,
    environment: &str,
) -> Result<Option<Left>, AdapterError> {
    let query = sql::publication(alias);
    let params = [SqlValue::Text(environment.to_owned())];
    let batches = connection.query_arrow(&query, &params).map_err(port)?;
    let texts = |index| Ok::<_, AdapterError>(text_column(&batches, index, &query)?.pop());
    let (manifest_id, document) = (texts(0)?, texts(1)?);
    // A row that the open transaction wrote is of no version yet.
    let version = int_column(&batches, 2, &query)?.pop().unwrap_or_default();
    Ok(manifest_id
        .zip(document)
        .map(|(manifest_id, document)| Left {
            manifest_id,
            document,
            version: VersionRef::new(version.to_string()),
        }))
}

impl DuckLakeAdapter {
    /// The last publication of `environment` that the store holds, `None` without one.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when the catalog cannot be read.
    pub fn left(&self, environment: &str) -> Result<Option<Left>, AdapterError> {
        let mut connection = self.connection();
        let alias = self.alias_name();
        if !has_table(connection.as_mut(), (alias, sql::PUBLICATION))? {
            return Ok(None);
        }
        left(connection.as_mut(), alias, environment)
    }

    /// Takes the publication `manifest_id` of `environment` out of the store: nothing is to be
    /// written about it.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when the catalog cannot be written.
    pub fn withdraw(&self, environment: &str, manifest_id: &str) -> Result<(), AdapterError> {
        let of = [environment, manifest_id].map(|text| SqlValue::Text(text.to_owned()));
        self.session().transaction("publication", |connection| {
            run(
                connection,
                &sql::withdraw_publication(self.alias_name()),
                &of,
            )
        })
    }
}

/// Runs the statement `sql` with `params`.
fn run(
    connection: &mut dyn DatabaseConnection,
    sql: &SqlText,
    params: &[SqlValue],
) -> Result<(), AdapterError> {
    connection.execute(sql, params).map(|_| ()).map_err(port)
}

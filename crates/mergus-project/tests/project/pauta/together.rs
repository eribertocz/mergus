//! Tests of the queries that DuckDB prepares in one statement: what is told of each is what
//! preparing it alone tells (MG-REQ-0604.1).

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use arrow::array::RecordBatch;
use mergus_ports::real::{RealDatabase, RealSqlParser};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, Extension,
    LoadedExtension, Message, PortError, ResultColumn, SessionLock, SqlText, SqlValue,
};
use mergus_project::{prepare_queries, read_query};

use super::declared;

/// The DuckDB of the release, which counts the queries it describes.
struct Counting {
    database: RealDatabase,
    described: Arc<AtomicUsize>,
    /// What describing a query fails with, when it does.
    failure: Option<PortError>,
}

/// A session of [`Counting`].
struct Counted {
    session: Box<dyn DatabaseConnection>,
    described: Arc<AtomicUsize>,
    failure: Option<PortError>,
}

impl Database for Counting {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(Counted {
            session: self.database.connect(location)?,
            described: Arc::clone(&self.described),
            failure: self.failure.clone(),
        }))
    }
}

impl DatabaseConnection for Counted {
    fn lock(&mut self, lock: &SessionLock) -> Result<(), PortError> {
        self.session.lock(lock)
    }

    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        self.session.execute(sql, params)
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        self.session.query_arrow(sql, params)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.session.append_arrow(table, batch)
    }

    fn attach_ducklake(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        self.session.attach_ducklake(catalog, access)
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        self.session.load_extension(extension)
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.session.loaded_extensions()
    }

    fn describe(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<ResultColumn>, PortError> {
        self.described.fetch_add(1, Ordering::Relaxed);
        match &self.failure {
            Some(failure) => Err(failure.clone()),
            None => self.session.describe(sql, params),
        }
    }
}

/// The files of the models `sql`. Each has the column `id`, or those that its query makes, and
/// reads the table `orders`.
#[cfg(test)]
fn project(sql: &[&str]) -> Vec<(String, String)> {
    let orders = "pauta: 1\nname: raw.orders\nexternal: true\ncolumns: {id: int64}\n";
    let mut files = vec![(
        "code/sources/orders.model.yaml".to_owned(),
        orders.to_owned(),
    )];
    for (at, sql) in sql.iter().enumerate() {
        let columns = match sql {
            sql if sql.contains("AS day") => "{day: int32, day_1: int32}",
            sql if sql.contains("AS total_1") => "{total_1: int32}",
            _ => "{id: int64}",
        };
        let model = format!(
            "pauta: 1\nname: gold.m{at}\ninputs: {{orders: raw.orders}}\n\
             code: {{duckdb: m{at}.sql}}\ncolumns: {columns}\n"
        );
        files.push((format!("code/models/m{at}.model.yaml"), model));
        files.push((format!("code/models/m{at}.sql"), (*sql).to_owned()));
    }
    files
}

/// The rules that the models `sql` break, each with the number of its model, or what
/// DuckDB fails with, and how many statements it described.
#[cfg(test)]
fn prepared(
    sql: &[&str],
    failure: Option<PortError>,
) -> (Result<Vec<(usize, String)>, PortError>, usize) {
    let files = project(sql);
    let files: Vec<_> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let (declarations, faults) = declared(&files);
    assert_eq!(faults, []);
    let parser = RealSqlParser::new();
    let queries: Vec<_> = (0..sql.len())
        .map(|at| {
            let name = format!("gold.m{at}");
            let model = declarations.iter().find(|it| it.name == name).unwrap();
            let read = read_query(model, &declarations, &parser).unwrap();
            (model, read.unwrap().expect("it reads its inputs"))
        })
        .collect();
    let database = Counting {
        database: RealDatabase::new(Path::new(env!("CARGO_TARGET_TMPDIR"))),
        described: Arc::default(),
        failure,
    };
    let models = queries.iter().map(|(model, query)| (*model, query));
    let faults = prepare_queries(&database, models, &declarations).map(|faults| {
        let number = |path: &str| {
            let name = path.trim_start_matches("code/models/m").split('.').next();
            name.unwrap().parse().unwrap()
        };
        let faults = faults.iter();
        let faults = faults.map(|it| (number(&it.path), it.rule.to_string()));
        let mut faults: Vec<_> = faults.collect();
        faults.dedup();
        faults
    });
    (faults, database.described.load(Ordering::Relaxed))
}

const RIGHT: &str = "SELECT id FROM orders";

/// Fifty queries are one statement, and only the one that gives other columns is looked at alone.
#[test]
fn mg_req_0604_1_many_queries_are_prepared_at_once() {
    let mut all = [RIGHT; 101];
    assert_eq!(prepared(&all, None), (Ok(vec![]), 3));
    all[70] = "SELECT id AS other FROM orders";
    let told = vec![(70, "T204".to_owned())];
    assert_eq!(prepared(&all, None), (Ok(told), 4));
    // One that DuckDB refuses leaves its fifty to be prepared one by one.
    all[70] = "SELECT missing FROM orders";
    let told = vec![(70, "T202".to_owned())];
    assert_eq!(prepared(&all, None), (Ok(told.clone()), 53));
    // A name that ends in a number is nothing by itself.
    let numbered = [RIGHT, "SELECT 1 AS total_1"];
    assert_eq!(prepared(&numbered, None), (Ok(vec![]), 1));
    // One alone is not prepared twice.
    let told = told.into_iter().map(|(_, rule)| (0, rule)).collect();
    assert_eq!(prepared(&all[70..71], None), (Ok(told), 1));
}

/// Being prepared with others changes nothing of what is told of a query.
#[test]
fn mg_req_0604_1_a_query_sees_nothing_of_another() {
    for (first, second, rules) in [
        // A column that only the other query gives.
        (
            "SELECT id AS total FROM orders",
            "SELECT total AS id FROM orders",
            vec![(0, "T204"), (1, "T202")],
        ),
        // A column twice, which a `WITH` gives another name.
        (RIGHT, "SELECT 1 AS day, 2 AS day", vec![(1, "T204")]),
        (RIGHT, "SELECT 1 AS day, 2 AS day_1", vec![]),
        // A column with the name that tells the queries apart.
        (
            "SELECT id, 1 AS \"\u{1}1\", 2 AS id FROM orders",
            RIGHT,
            vec![(0, "T204")],
        ),
        // A comment at the end, and a `;`.
        (
            "SELECT id FROM orders; -- all",
            "FROM orders -- all",
            vec![],
        ),
    ] {
        let rules = rules.into_iter().map(|(at, rule)| (at, rule.to_owned()));
        let (told, _) = prepared(&[first, second], None);
        assert_eq!(told, Ok(rules.collect()), "{first} | {second}");
    }
}

/// A DuckDB that fails says nothing of the queries.
#[test]
fn mg_req_0604_1_a_database_that_fails_is_told() {
    let failure = PortError::Failed(Message::said("it stopped"));
    for count in [1, 2] {
        let (told, described) = prepared(&[RIGHT; 2][..count], Some(failure.clone()));
        assert_eq!((told, described), (Err(failure.clone()), 1));
    }
}

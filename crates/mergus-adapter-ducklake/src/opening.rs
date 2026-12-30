//! The statements that open a store in other programs (MG-REQ-0544.4).

use mergus_contracts::generated::mergus_events_v1::StoreOpen;
use mergus_ports::{DuckLakeCatalog, is_local, quote_literal, sql};
use serde_json::Value;

use crate::manifest_location;

/// The statements that attach `catalog` to read it, without the user nor the password of a
/// PostgreSQL connection.
#[must_use]
pub fn opening_statements(catalog: &DuckLakeCatalog) -> Vec<String> {
    let postgres = catalog.postgres().is_some();
    let kind = if postgres {
        sql!("postgres")
    } else {
        sql!("sqlite")
    };
    let mut extensions = vec![sql!("ducklake"), kind];
    if catalog.encrypted {
        extensions.push(sql!("httpfs"));
    }
    let mut lines: Vec<_> = extensions
        .iter()
        .map(|name| {
            sql!("INSTALL {name}; LOAD {name};", name)
                .as_str()
                .to_owned()
        })
        .collect();
    let folder = quote_literal(&catalog.data_path);
    let mut options = sql!("READ_ONLY, DATA_PATH {folder}", folder);
    if postgres {
        let schema = quote_literal(catalog.schema());
        options.push(&sql!(", META_SCHEMA {schema}", schema));
    }
    let mut place = manifest_location(catalog);
    // MG-REQ-1052: who copies the lines asks for a verified server too.
    if catalog.postgres().is_some_and(|given| !is_local(given)) {
        place.push_str(" sslmode=verify-full");
    }
    let place = quote_literal(&place);
    let attach = sql!("ATTACH {place} AS store ({options});", place, options);
    lines.push(attach.as_str().to_owned());
    lines.push("USE store.gold;".to_owned());
    lines
}

/// How other programs open `catalog`, for DuckDB and for Python.
#[must_use]
pub fn opening(catalog: &DuckLakeCatalog) -> StoreOpen {
    let duckdb = opening_statements(catalog);
    StoreOpen {
        python: opening_in_python(&duckdb),
        duckdb,
        server: catalog.postgres().is_some(),
    }
}

/// The lines of Python that run `statements`.
fn opening_in_python(statements: &[String]) -> Vec<String> {
    let mut lines = vec![
        "import duckdb".to_owned(),
        "store = duckdb.connect()".to_owned(),
    ];
    let run = |line: &String| format!("store.execute({})", Value::from(line.as_str()));
    lines.extend(statements.iter().map(run));
    lines
}

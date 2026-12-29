//! MG-REQ-0406.5: a column of a files source that looks personal is held as one of a
//! database source is: it never reaches raw, the other columns load, and the load reports an
//! `MG-1008` warning naming it.

use mergus_load::FileOutcome;
use mergus_project::{ConfigFile, Source};
use serde_json::json;

use crate::files::world::{LOCATION, World};

#[cfg(test)]
/// The source `exports` declaring the CSV table `orders`, keyed by `id`, with no decision.
fn source() -> Source {
    let value = json!({
        "kind": "files",
        "location": LOCATION,
        "tables": { "orders": { "path": "*.csv", "format": "csv", "key": "id" } },
    });
    Source {
        name: "exports".to_owned(),
        file: ConfigFile {
            path: "code/sources/exports.toml".to_owned(),
            canonical: value.to_string(),
            value,
        },
    }
}

#[cfg(test)]
/// The incident of column `column`, of `kind`, of `exports.orders` (MG-REQ-0406.2).
fn incident(column: &str, kind: &str) -> String {
    format!(
        "table exports.orders: column {column} looks personal ({kind}) and was not loaded; add \
         one of these lines under [pii] in code/sources/exports.toml:\n\
         \"orders.{column}\" = \"block\"\n\
         \"orders.{column}\" = \"pseudonymize\"\n\
         \"orders.{column}\" = {{ allow = true, reason = \"<why>\" }}\n\
         \"orders.{column}\" = {{ none = true, reason = \"<why>\" }}"
    )
}

#[cfg(test)]
/// The incidents of `outcome`, each checked to carry `MG-1008`.
fn incidents(outcome: &FileOutcome) -> Vec<String> {
    outcome
        .held
        .iter()
        .map(|held| {
            assert_eq!(held.code(), "MG-1008");
            held.to_string()
        })
        .collect()
}

#[cfg(test)]
/// The names of the columns of `rows` that are not Mergus's.
fn names(rows: &arrow::array::RecordBatch) -> Vec<String> {
    rows.schema()
        .fields()
        .iter()
        .map(|field| field.name().clone())
        .filter(|name| !name.starts_with('_'))
        .collect()
}

#[test]
fn mg_req_0406_suspected_pii_column_held_files() {
    let mut world = World::new("held");
    // `contact` has a first non-null value in the second file only.
    world.write("a.csv", b"id,email,contact,city\n1,ana@example.com,,Lima\n");
    world.write(
        "b.csv",
        b"id,email,contact,city\n2,,bob@example.com,Cusco\n",
    );
    let outcome = world.load(&source()).unwrap();
    for rows in [world.current(), world.changes()] {
        assert_eq!(names(&rows), ["id", "city"]);
    }
    assert_eq!(world.current().num_rows(), 2);
    assert_eq!(
        incidents(&outcome),
        [incident("email", "email"), incident("contact", "email")]
    );
    assert!(outcome.passed.is_empty(), "{:?}", outcome.passed);
    world.write(
        "c.csv",
        b"id,city,telefono,region\n3,Quito,+51 999 888 777,north\n",
    );
    let outcome = world.load(&source()).unwrap();
    assert_eq!(names(&world.current()), ["id", "city", "region"]);
    // Only the files read are checked: `c.csv` lacks the columns held before.
    assert_eq!(incidents(&outcome), [incident("telefono", "phone")]);
    let notices: Vec<String> = outcome.passed.iter().map(ToString::to_string).collect();
    assert_eq!(
        notices,
        ["table exports.orders: new column region passed the PII detector"]
    );
}

#[test]
fn mg_req_0406_6_flagged_key_stops_the_table_files() {
    let mut world = World::new("held-key");
    world.write("a.csv", b"email,city\nana@example.com,Lima\n");
    let value = json!({
        "kind": "files",
        "location": LOCATION,
        "tables": { "orders": { "path": "*.csv", "format": "csv", "key": "email" } },
    });
    let keyed = Source {
        name: "exports".to_owned(),
        file: ConfigFile {
            path: "code/sources/exports.toml".to_owned(),
            canonical: value.to_string(),
            value,
        },
    };
    let error = world.load(&keyed).unwrap_err();
    assert_eq!(error.code(), Some("MG-1009"), "{error}");
    let message = error.to_string();
    assert!(
        message.contains("table exports.orders: column email looks personal (email)")
            && message.contains("\"orders.email\" = { none = true, reason = \"<why>\" }"),
        "{message}"
    );
    assert_eq!(world.store.failed_loads(), ["MG-1009"]);
}

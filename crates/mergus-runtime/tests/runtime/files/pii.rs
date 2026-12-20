//! MG-REQ-1031: the `[pii]` decisions of a files source are applied while its files are
//! read, from the first load, so that blocked and pseudonymized values never reach raw.

use mergus_project::{ConfigFile, Source};
use mergus_security::{NormalForm, PiiKey, SecretString};
use serde_json::{Value, json};

use crate::files::world::{LOCATION, World, column};

#[cfg(test)]
/// The source `exports` declaring the CSV table `orders`, keyed by `id`, with `pii`.
fn source(pii: Value) -> Source {
    with_table(
        json!({ "path": "*.csv", "format": "csv", "key": "id" }),
        pii,
    )
}

#[cfg(test)]
/// The source `exports` declaring `orders` with `table`, with `pii`.
fn with_table(table: Value, pii: Value) -> Source {
    let value = json!({
        "kind": "files",
        "location": LOCATION,
        "tables": { "orders": table },
        "pii": pii,
    });
    Source {
        name: "exports".to_owned(),
        file: ConfigFile {
            path: "sources/exports.toml".to_owned(),
            canonical: value.to_string(),
            value,
        },
    }
}

#[cfg(test)]
/// The key of the pseudonyms, of 32 bytes.
fn key() -> PiiKey {
    PiiKey::new(SecretString::from("0123456789abcdef0123456789abcdef")).unwrap()
}

#[test]
fn mg_req_1031_pii_applied_before_raw_files() {
    let mut world = World::new("pii");
    world.write(
        "a.csv",
        b"id,phone,email,tax_id\n1,555-0100, Ana@Example.COM ,12.345.678\n2,555-0101,,87654321\n",
    );
    world.pii_key = Some(key());
    let decided = source(json!({
        "orders.phone": "block",
        "orders.email": "pseudonymize",
        "orders.tax_id": { "pseudonymize": "digits" },
    }));
    world.load(&decided).unwrap();
    let key = key();
    for rows in [world.current(), world.changes()] {
        let schema = rows.schema();
        // MG-REQ-1031.3: a blocked column is absent from raw.
        assert!(schema.field_with_name("phone").is_err(), "{schema:?}");
        let mut ids = column(&rows, "id");
        ids.sort();
        assert_eq!(ids, [Some("1".to_owned()), Some("2".to_owned())]);
        let order: Vec<usize> = column(&rows, "id")
            .iter()
            .map(|id| usize::from(id.as_deref() != Some("1")))
            .collect();
        let at = |name: &str| {
            let values = column(&rows, name);
            let mut sorted = vec![None, None];
            for (index, value) in order.iter().zip(values) {
                sorted[*index] = value;
            }
            sorted
        };
        // MG-REQ-1033: the value is hashed as cast, unless the decision names a form; NULL
        // stays NULL.
        assert_eq!(
            at("email"),
            [key.pseudonym(None, Some(" Ana@Example.COM ")), None]
        );
        assert_eq!(
            at("tax_id"),
            [
                key.pseudonym(Some(NormalForm::Digits), Some("12.345.678")),
                key.pseudonym(Some(NormalForm::Digits), Some("87654321")),
            ]
        );
    }
}

#[test]
fn mg_req_1031_pii_needs_its_key_for_files() {
    let mut world = World::new("pii-no-key");
    world.write("a.csv", b"id,email\n1,ana@example.com\n");
    let error = world
        .load(&source(json!({ "orders.email": "pseudonymize" })))
        .unwrap_err();
    assert_eq!(error.code(), Some("MG-1003"), "{error}");
}

#[test]
fn mg_req_1031_pii_decided_column_a_file_lacks_stops_the_table() {
    let mut world = World::new("pii-missing");
    world.write("a.csv", b"id,email\n1,ana@example.com\n");
    world.pii_key = Some(key());
    let error = world
        .load(&source(json!({ "orders.phone": "block" })))
        .unwrap_err();
    assert_eq!(error.code(), Some("MG-1005"), "{error}");
    let message = error.to_string();
    assert!(
        message.contains("`orders`") && message.contains("`phone`"),
        "{message}"
    );
    assert!(world.raw.commits() == 0);
}

#[test]
fn mg_req_1031_pii_names_raw_columns_of_files() {
    // MG-REQ-0455.5: a `[pii]` key names the raw column: a `rename` target, and the raw name
    // a column is numbered to.
    let mut world = World::new("pii-raw-names");
    world.write(
        "a.csv",
        b"id,Correo,Ciudad,ciudad\n1,ana@example.com,Ana,ana\n",
    );
    world.pii_key = Some(key());
    let decided = with_table(
        json!({
            "path": "*.csv", "format": "csv", "key": "id",
            "rename": { "Correo": "email" },
        }),
        json!({ "orders.email": "block", "orders.ciudad_1": "pseudonymize" }),
    );
    world.load(&decided).unwrap();
    let current = world.current();
    let schema = current.schema();
    assert!(schema.field_with_name("email").is_err(), "{schema:?}");
    assert!(schema.field_with_name("Correo").is_err(), "{schema:?}");
    assert_eq!(column(&current, "Ciudad"), [Some("Ana".to_owned())]);
    assert_eq!(
        column(&current, "ciudad_1"),
        [key().pseudonym(None, Some("ana"))]
    );
}

//! MG-REQ-1031: the `[pii]` decisions of a files source are applied while its files are
//! read, from the first load, so that blocked and pseudonymized values never reach raw.

use arrow::array::RecordBatch;
use arrow::datatypes::DataType;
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
            path: "code/sources/exports.toml".to_owned(),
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

/// MG-REQ-1031.3: only the pseudonymized column is a `VARCHAR`; the others keep their type.
#[test]
fn mg_req_1031_3_a_pseudonym_is_text_and_the_rest_keep_their_type() {
    let mut world = World::new("pii-types");
    world.write("a.csv", b"id,tax_id\n1,123\n");
    world.pii_key = Some(key());
    let decided = source(json!({ "orders.tax_id": "pseudonymize" }));
    world.load(&decided).unwrap();
    let schema = world.current().schema();
    let type_of = |name: &str| schema.field_with_name(name).unwrap().data_type().clone();
    assert_eq!(type_of("tax_id"), DataType::Utf8);
    assert_eq!(type_of("id"), DataType::Int64);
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
    assert_eq!(world.store.failed_loads(), ["MG-1005"]);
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

/// The rows of `decided` in raw after a load of one file and a load of a second one, whose
/// integers are wider and take the masked types raw has.
#[cfg(test)]
fn two_files(decided: &Source, key: &PiiKey) -> RecordBatch {
    let mut world = World::new("pii-dev");
    world.pii_key = Some(key.clone());
    world.write(
        "owner=ana/a.csv",
        b"id,email,born\n7,ana@example.com,1990-05-06\n8,,\n",
    );
    world.load(decided).unwrap();
    world.write(
        "owner=ana/b.csv",
        b"id,email,born\n99999999999999999999,bob@example.com,2001-02-03\n",
    );
    world.load(decided).unwrap();
    world.current()
}

/// MG-REQ-1205.3: the files of a `dev-*` environment are masked as its databases are, their
/// hive columns too, and a table whose key is masked is read as one without `key`
/// (MG-REQ-1205.4).
#[test]
fn mg_req_1205_dev_raw_all_rows_masked_files() {
    let allow = json!({ "allow": true, "reason": "needed" });
    let decided = with_table(
        json!({ "path": "**/*.csv", "format": "csv", "key": "id", "hive_partitioning": true }),
        json!({
            "orders.id": allow,
            "orders.email": allow,
            "orders.born": allow,
            "orders.owner": allow,
        }),
    );
    let key = PiiKey::dev(SecretString::from("0123456789abcdef0123456789abcdef")).unwrap();
    let rows = two_files(&decided, &key);
    let sorted = |name: &str| {
        let mut values = column(&rows, name);
        values.sort();
        values
    };
    let expected = |mut values: Vec<Option<String>>| {
        values.sort();
        values
    };
    let number = |value: &str| Some(key.masked_integer(value).to_string());
    assert_eq!(
        sorted("id"),
        expected(vec![
            number("7"),
            number("8"),
            number("99999999999999999999")
        ])
    );
    let pseudonym = |value: &str| key.pseudonym(None, Some(value));
    assert_eq!(
        sorted("email"),
        expected(vec![
            pseudonym("ana@example.com"),
            None,
            pseudonym("bob@example.com")
        ])
    );
    let day = |value: &str| Some(value.to_owned());
    assert_eq!(sorted("born"), [None, day("1990-01-01"), day("2001-01-01")]);
    assert_eq!(
        sorted("owner"),
        [pseudonym("ana"), pseudonym("ana"), pseudonym("ana")]
    );
}

/// MG-REQ-1205.4: two dates of one year are masked to one value: a key of them would be
/// repeated, so the files are read as a table without `key`.
#[test]
fn mg_req_1205_4_files_with_a_masked_key_repeat_none() {
    let mut world = World::new("pii-dev-key");
    let secret = SecretString::from("0123456789abcdef0123456789abcdef");
    world.pii_key = Some(PiiKey::dev(secret).unwrap());
    world.write("a.csv", b"born,city\n1990-05-06,Lima\n1990-07-08,Cusco\n");
    let decided = with_table(
        json!({ "path": "*.csv", "format": "csv", "key": "born" }),
        json!({ "orders.born": { "allow": true, "reason": "needed" } }),
    );
    world.load(&decided).unwrap();
    let day = Some("1990-01-01".to_owned());
    assert_eq!(column(&world.current(), "born"), [day.clone(), day]);
}

/// MG-REQ-1205.3 masks what is decided `allow`, and only in a `dev-*` environment: a column
/// with `none` or with no decision passes there, and an `allow` one passes with the key of
/// another environment.
#[test]
fn mg_req_1205_only_the_dev_key_masks_files() {
    let secret = || SecretString::from("0123456789abcdef0123456789abcdef");
    let dev = PiiKey::dev(secret()).unwrap();
    for (key, allowed) in [
        (dev.clone(), dev.masked_integer("42").to_string()),
        (key(), "42".to_owned()),
    ] {
        let mut world = World::new("pii-only-dev");
        world.pii_key = Some(key);
        world.write("a.csv", b"id,small,public,plain\n1,42,43,44\n");
        let decided = source(json!({
            "orders.small": { "allow": true, "reason": "needed" },
            "orders.public": { "none": true, "reason": "public" },
        }));
        world.load(&decided).unwrap();
        let rows = world.current();
        let value = |name: &str| column(&rows, name).remove(0).unwrap();
        assert_eq!(
            [value("small"), value("public"), value("plain")],
            [allowed, "43".to_owned(), "44".to_owned()]
        );
    }
}

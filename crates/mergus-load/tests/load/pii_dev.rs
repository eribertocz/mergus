//! MG-REQ-1205: raw of a `dev-*` environment holds every row, with the values of its PII
//! masked. The source is a real DuckDB in memory, as in [`crate::pii`].

use arrow::datatypes::DataType;
use mergus_cycle::masked_models;
use mergus_project::Source;
use mergus_security::{PiiKey, SecretString};
use serde_json::json;

use crate::pii::{KEY, World, column, source};

#[cfg(test)]
/// The key of a `dev-*` environment.
fn dev_key() -> PiiKey {
    PiiKey::dev(SecretString::from("fedcba9876543210fedcba9876543210")).unwrap()
}

#[cfg(test)]
/// `values` as [`column`] gives them.
fn texts(values: &[Option<&str>]) -> Vec<Option<String>> {
    values
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

/// Raw after two loads of the whole table, by chunks, with `key`: every row, never a sample,
/// and the second load finds them unchanged.
#[cfg(test)]
fn loaded_twice(source: &Source, key: &PiiKey, changes: &[&str]) -> World {
    let mut world = World::default();
    for _ in 0..2 {
        let (outcome, _) = world.load(source, Some(key), changes, (Some(2), None));
        outcome.unwrap();
    }
    assert_eq!(
        world.store.latest("raw.erp__customers__changes").num_rows(),
        3
    );
    world
}

/// MG-REQ-1205: raw of a `dev-*` environment holds every row, with pseudonyms of the dev key
/// and every `allow` column masked by its type.
#[test]
fn mg_req_1205_dev_raw_all_rows_masked() {
    let key = dev_key();
    let allow = json!({ "allow": true, "reason": "needed" });
    let source = source(json!({
        "customers.email": allow,
        "customers.phone": "pseudonymize",
        "customers.passport": allow,
        "customers.small": allow,
    }));
    let changes = [
        "ALTER TABLE erp.customers ADD COLUMN passport HUGEINT",
        "ALTER TABLE erp.customers ADD COLUMN small SMALLINT",
        "UPDATE erp.customers SET passport = 170141183460469231731687303715884105727, \
         small = 42 WHERE id = 1",
        "UPDATE erp.customers SET passport = 42 WHERE id = 3",
    ];
    let world = loaded_twice(&source, &key, &changes);
    let rows = world.current();
    let pseudonym = |value: &str| key.pseudonym(None, Some(value));
    let (ana, bob) = (pseudonym(" Ana@Example.COM "), pseudonym("bob@example.com"));
    assert_eq!(column(&rows, "email"), [ana, None, bob]);
    assert_eq!(
        column(&rows, "phone"),
        [
            pseudonym("+34 612 345 678"),
            pseudonym("555-123-4567"),
            None
        ]
    );
    // The same integer is the same number, whatever its type.
    let number = |value: &str| Some(key.masked_integer(value).to_string());
    assert_eq!(
        column(&rows, "passport"),
        [
            number("170141183460469231731687303715884105727"),
            None,
            number("42")
        ]
    );
    assert_eq!(column(&rows, "small"), [number("42"), None, None]);
    for masked in ["passport", "small"] {
        let values = rows.column_by_name(masked).unwrap();
        assert_eq!(values.data_type(), &DataType::Int64, "{masked}");
    }
}

/// MG-REQ-1205.3: a masked date or timestamp is the first instant of its year, a value of
/// another type is NULL, each in its own type, and `none` passes unchanged.
#[test]
fn mg_req_1205_3_other_types_keep_their_type() {
    let allow = json!({ "allow": true, "reason": "needed" });
    let source = source(json!({
        "customers.joined": allow,
        "customers.seen": allow,
        "customers.height": allow,
        "customers.city": { "none": true, "reason": "public" },
    }));
    let changes = [
        "ALTER TABLE erp.customers ADD COLUMN seen TIMESTAMP",
        "ALTER TABLE erp.customers ADD COLUMN height DECIMAL(5, 2)",
        "UPDATE erp.customers SET seen = TIMESTAMP '2025-07-04 10:11:12', height = 1.75 \
         WHERE id = 1",
    ];
    let world = loaded_twice(&source, &dev_key(), &changes);
    let rows = world.current();
    assert_eq!(
        column(&rows, "joined"),
        texts(&[Some("2026-01-01"), None, Some("2025-01-01")])
    );
    assert_eq!(
        column(&rows, "seen"),
        texts(&[Some("2025-01-01T00:00:00"), None, None])
    );
    assert_eq!(column(&rows, "height"), [None, None, None]);
    let height = rows.schema().field_with_name("height").unwrap().clone();
    assert_eq!(height.data_type(), &DataType::Decimal128(5, 2));
    assert_eq!(
        column(&rows, "city"),
        texts(&[Some("Lima"), Some("Cusco"), Some("Quito")])
    );
}

/// MG-REQ-1205.3 is about `dev-*` environments only: with the key of another, `allow` passes
/// unchanged.
#[test]
fn mg_req_1205_only_the_dev_key_masks() {
    let source = source(json!({ "customers.email": { "allow": true, "reason": "needed" } }));
    let mut world = World::default();
    let key = PiiKey::new(SecretString::from(KEY)).unwrap();
    let (outcome, _) = world.load(&source, Some(&key), &[], (None, None));
    outcome.unwrap();
    assert_eq!(
        column(&world.current(), "email"),
        texts(&[Some(" Ana@Example.COM "), None, Some("bob@example.com")])
    );
}

/// MG-REQ-1205.4: a table whose key, incremental or delete column is masked is read whole in
/// each load, and the rows its delete column marks are left out.
#[test]
fn mg_req_1205_4_a_masked_key_reads_the_table_whole() {
    let key = dev_key();
    let mut source = source(json!({
        "customers.id": { "allow": true, "reason": "needed" },
        "customers.joined": { "allow": true, "reason": "needed" },
    }));
    let table = &mut source.file.value["tables"]["customers"];
    table["incremental"] = json!("joined");
    table["deletes"] = json!({ "column": "notes" });
    let mut world = World::default();
    // `notes` marks rows 1 and 3 deleted.
    let (outcome, _) = world.load(&source, Some(&key), &[], (Some(2), None));
    outcome.unwrap();
    assert_eq!(column(&world.current(), "city"), texts(&[Some("Cusco")]));
    // Row 1 is no longer marked, and row 2 left the source.
    let changes = [
        "UPDATE erp.customers SET notes = NULL WHERE id = 1",
        "DELETE FROM erp.customers WHERE id = 2",
    ];
    let (outcome, _) = world.load(&source, Some(&key), &changes, (Some(2), None));
    outcome.unwrap();
    let rows = world.current();
    assert_eq!(column(&rows, "city"), texts(&[Some("Lima")]));
    assert_eq!(
        column(&rows, "id"),
        [Some(key.masked_integer("1").to_string())]
    );
    assert_eq!(column(&rows, "joined"), texts(&[Some("2026-01-01")]));
}

/// MG-REQ-1203.6: a `dev-*` environment computes from its own raw the models that read a
/// table with a column decided `pseudonymize` or `allow`, directly or through other models.
#[test]
fn mg_req_1203_6_models_of_masked_tables_are_never_reused() {
    let reads =
        |inputs: &[&str]| -> Vec<String> { inputs.iter().map(|&input| input.to_owned()).collect() };
    let models = [
        ("report", reads(&["clients", "days"])),
        ("clients", reads(&["raw.ERP__Customers"])),
        ("history", reads(&["raw.erp__customers__changes"])),
        ("days", reads(&["raw.seed__days"])),
        ("weeks", reads(&["days"])),
    ];
    let models: Vec<(&str, &[String])> = models
        .iter()
        .map(|(name, inputs)| (*name, inputs.as_slice()))
        .collect();
    let own = |decision: serde_json::Value| -> Vec<String> {
        let sources = [source(json!({ "customers.email": decision }))];
        masked_models(&models, &sources).into_iter().collect()
    };
    let allow = json!({ "allow": true, "reason": "needed" });
    for decision in [json!("pseudonymize"), allow] {
        assert_eq!(own(decision), ["clients", "history", "report"]);
    }
    for decision in [json!("block"), json!({ "none": true, "reason": "public" })] {
        assert!(own(decision).is_empty());
    }
}

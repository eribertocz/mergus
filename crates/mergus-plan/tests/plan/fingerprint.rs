//! Fingerprints: MG-REQ-0711, MG-REQ-0712 and MG-REQ-0743.

use crate::common;

use std::collections::BTreeMap;

use common::{fingerprint_of, model, planned, read, request, shop};
use mergus_contracts::hash::sha256_hex;
use mergus_plan::{FingerprintInputs, PlanModel, fingerprint};
use mergus_sim::WrittenModel;
use serde_json::{Value, json};

/// The fingerprint of `fact_sales` in the plan of `models` with the raw version and engine
/// versions of `edit`.
fn fact_sales(models: &[PlanModel], edit: impl Fn(&mut mergus_plan::PlanRequest)) -> String {
    let mut request = request(&["dim_customer", "fact_sales", "stg_orders"]);
    edit(&mut request);
    fingerprint_of(&planned(models, &request), "fact_sales")
}

#[test]
fn mg_req_0711_fingerprint_changes_with_each_input() {
    let base = fact_sales(&shop(), |_| {});
    assert_eq!(base, fact_sales(&shop(), |_| {}));
    // Its code and its configuration.
    let mut code = shop();
    code[2].code.push_str("WHERE 1 = 1\n");
    let mut config = shop();
    config[2]
        .config
        .insert("tags".to_owned(), json!(["finance"]));
    // The fingerprint of an upstream model, here changed by the code of `stg_orders`.
    let mut upstream = shop();
    upstream[0].code.push_str("-- changed\n");
    let changed = [
        fact_sales(&code, |_| {}),
        fact_sales(&config, |_| {}),
        fact_sales(&upstream, |_| {}),
        // The version of a raw input, which reaches `fact_sales` through `stg_orders`.
        fact_sales(&shop(), |request| {
            request
                .versions
                .insert("raw.orders".to_owned(), Some("v2".to_owned()));
        }),
        // The engine versions.
        fact_sales(&shop(), |request| {
            request
                .engines
                .insert("duckdb".to_owned(), "1.2.0".to_owned());
        }),
    ];
    for (index, print) in changed.iter().enumerate() {
        assert_ne!(*print, base, "case {index}");
    }
}

#[test]
fn mg_req_0712_unchanged_model_skipped() {
    let models = shop();
    let first = planned(&models, &request(&["stg_orders"]));
    let print = fingerprint_of(&first, "stg_orders");
    let mut again = request(&["stg_orders"]);
    again.available.insert(print.clone());
    let second = planned(&models, &again);
    let step = &second.document().steps[0];
    assert_eq!(step.fingerprint, print);
    assert_eq!(serde_json::to_value(step.action).unwrap(), json!("skip"));
}

/// The fingerprint of the object built from these parts.
fn of(
    code: &str,
    config: &[(&str, Value)],
    inputs: &[(&str, Option<&str>)],
    engines: &[(&str, &str)],
) -> String {
    let owned = |pairs: &[(&str, Value)]| -> BTreeMap<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect()
    };
    let inputs = inputs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.map(str::to_owned)))
        .collect();
    let engines = engines
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    fingerprint(&FingerprintInputs {
        code,
        config: &owned(config),
        inputs: &inputs,
        engines: &engines,
    })
}

#[test]
fn mg_req_0743_plan_id_and_fingerprint_inputs() {
    let empty = cases::encoding();
    cases::each_hashed_field(&empty);
    cases::nothing_else();
    cases::plan_id_without_itself();
}

#[cfg(test)]
mod cases {
    use super::*;

    /// SHA-256 in lowercase hexadecimal of canonical JSON; returns the fingerprint of
    /// `SELECT 1` with every other field empty.
    pub(super) fn encoding() -> String {
        let empty = of("SELECT 1", &[], &[], &[]);
        let expected = r#"{"code":"SELECT 1","config":{},"engines":{},"inputs":{},"output_contract":null,"parameters":{}}"#;
        assert_eq!(empty, sha256_hex(expected.as_bytes()));
        let mut bare = model("a", &[]);
        bare.code = "SELECT 1".to_owned();
        bare.config.clear();
        let planned = planned(&[bare], &request(&["a"]));
        assert_eq!(fingerprint_of(&planned, "a"), empty);
        empty
    }

    /// One case per hashed field.
    pub(super) fn each_hashed_field(empty: &str) {
        // `code`: CRLF is turned into LF, any other change gives another fingerprint.
        assert_eq!(
            mergus_plan::lf_text("SELECT 1\r\nFROM t\r\n"),
            "SELECT 1\nFROM t\n"
        );
        assert_ne!(of("SELECT 2", &[], &[], &[]), empty);
        // `config`.
        let tags = [("tags", json!(["a"]))];
        assert_ne!(of("SELECT 1", &tags, &[], &[]), empty);
        // `inputs`: an upstream fingerprint or a version, and `null`.
        let null = of("SELECT 1", &[], &[("raw.t", None)], &[]);
        let version = of("SELECT 1", &[], &[("raw.t", Some("v1"))], &[]);
        assert!(null != empty && version != empty && null != version);
        // `engines`.
        let engines = [("duckdb", "1.2.0")];
        assert_ne!(of("SELECT 1", &[], &[], &engines), empty);
    }

    /// Nothing else enters a fingerprint: neither what only describes the table, nor the names of
    /// its inputs, nor its identifier. Its columns and the function of its code do.
    pub(super) fn nothing_else() {
        let written = |input: &str, column: &str| {
            WrittenModel::sql("gold.a", &[input], &[column], "SELECT 1")
        };
        let base = written("b: raw.b", "id: int64");
        let of = |written: &WrittenModel, code: &str| {
            let model = PlanModel::from_project(&read(written, code, &[]));
            let mut request = request(&["gold.a"]);
            for table in ["raw.b", "raw.c"] {
                request.versions.insert(table.to_owned(), None);
            }
            fingerprint_of(&planned(&[model], &request), "gold.a")
        };
        let print = of(&base, "SELECT 1\r\n");
        let said = base
            .clone()
            .with("description: The a.\nowner: sales\ntags: [b, a]");
        assert_eq!(of(&said, "SELECT 1\n"), print);
        assert_eq!(of(&written("b: raw.c", "id: int64"), "SELECT 1\n"), print);
        assert_ne!(of(&written("c: raw.b", "id: int64"), "SELECT 1\n"), print);
        assert_ne!(of(&written("b: raw.b", "id: int16"), "SELECT 1\n"), print);
        let required = written("b: raw.b", "id: {type: int64, required: true}");
        assert_ne!(of(&required, "SELECT 1\n"), print);
        let python = |function: &str| {
            let code = (function, "x");
            of(
                &WrittenModel::python("gold.a", &["raw.b"], &["id: int64"], code),
                "x",
            )
        };
        assert_ne!(python("one"), python("two"));
    }

    /// `plan_id`: every other field enters it, `plan_id` itself does not.
    pub(super) fn plan_id_without_itself() {
        let models = shop();
        let dev = planned(&models, &request(&["fact_sales"]));
        let mut other = request(&["fact_sales"]);
        other.environment = "prod".to_owned();
        assert_ne!(dev.plan_id(), planned(&models, &other).plan_id());
        let mut value = dev.valid().value().clone();
        value.as_object_mut().unwrap().remove("plan_id");
        let canonical = mergus_contracts::canonical_json(&value);
        assert_eq!(dev.plan_id(), sha256_hex(canonical.as_bytes()));
    }
}

/// A raw table without a token is an internal error, never a silent `null`: a `null` is the
/// token before the first load (MG-REQ-0711.3).
#[test]
fn mg_req_0711_table_without_token_is_an_error() {
    let mut before = request(&["stg_orders"]);
    let first = fingerprint_of(&planned(&shop(), &before), "stg_orders");
    let token = Some("0197".to_owned());
    before.versions.insert("raw.orders".to_owned(), token);
    let loaded = fingerprint_of(&planned(&shop(), &before), "stg_orders");
    assert_ne!(first, loaded);

    before.versions.clear();
    let error = mergus_plan::plan(&shop(), &before).unwrap_err();
    assert_eq!(
        error.to_string(),
        "internal error: model `stg_orders` reads `raw.orders`, which has no raw token"
    );
}

/// MG-REQ-0384.1 and MG-REQ-0658: how a person writes a value does not change the
/// fingerprint; another value does.
#[test]
fn mg_req_0384_a_value_has_one_fingerprint_however_it_is_written() {
    let of = |option: &str, value: &str| {
        let mut models = shop();
        models[2].config.insert(option.to_owned(), json!(value));
        fact_sales(&models, |_| {})
    };
    let of = |value| of("partition_by", value);
    let month = of("date_trunc('month', day)");
    assert_eq!(month, of("DATE_TRUNC('month',day)"));
    assert_ne!(month, of("date_trunc('year', day)"));
}

/// MG-REQ-0743: what only describes a table, or says when it is made, is in no fingerprint; what
/// says its rows is.
#[test]
fn mg_req_0743_what_describes_a_table_is_in_no_fingerprint() {
    let of = |line: &str| {
        let written = WrittenModel::sql("gold.a", &[], &["id: int64"], "SELECT 1 AS id").with(line);
        let read = read(&written, "SELECT 1", &[]);
        let config = mergus_plan::effective_config(&read);
        let model = PlanModel::from_project(&read);
        let print = fingerprint_of(&planned(&[model], &request(&["gold.a"])), "gold.a");
        (config, print)
    };
    let plain = of("");
    assert!(plain.0.contains_key("columns"));
    for line in ["description: one", "owner: sales", "tags: [a, b]"] {
        assert_eq!(of(line), plain, "{line}");
    }
    for line in ["key: [id]", "stored: false"] {
        assert_ne!(of(line), plain, "{line}");
    }
    // Only a model that is not stored says so, and `true` is what nothing says.
    assert_eq!(of("stored: true"), plain);
    assert_eq!(plain.0.get("stored"), None);
    assert_eq!(of("stored: false").0.get("stored"), Some(&json!(false)));
}

/// MG-REQ-0743: the type of each column and whether it is `required` are part of the fingerprint.
#[test]
fn mg_req_0743_the_columns_are_part_of_the_fingerprint() {
    let of = |column: &str| {
        let written = WrittenModel::sql("gold.a", &[], &[column], "SELECT 1 AS id");
        let model = PlanModel::from_project(&read(&written, "SELECT 1", &[]));
        fingerprint_of(&planned(&[model], &request(&["gold.a"])), "gold.a")
    };
    let plain = of("id: int64");
    let same = of("id: {type: int64, description: one}");
    assert_eq!(same, plain);
    assert_ne!(of("id: int32"), plain);
    assert_ne!(of("id: {type: int64, required: true}"), plain);
}

/// MG-REQ-0743: the checks of a model are part of its fingerprint.
#[test]
fn mg_req_0743_checks_are_part_of_the_fingerprint() {
    let of = |tests: &[&str]| {
        let written = WrittenModel::sql("gold.a", &[], &["id: int64"], "SELECT 1 AS id");
        let model = PlanModel::from_project(&read(&written, "SELECT 1", tests));
        fingerprint_of(&planned(&[model], &request(&["gold.a"])), "gold.a")
    };
    assert_ne!(of(&["allowed id [1]"]), of(&[]));
    assert_ne!(of(&["allowed id [1]"]), of(&["allowed id [1, 2]"]));
}

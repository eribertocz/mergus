//! MG-REQ-0265: what a command prints for a person travels as data in its `run_finished`.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_security::SecretRef;
use mergus_sim::{SimKeychain, SimRandom};
use serde_json::{Value, json};

use super::{NoInput, Outcome, PROJECT, ROOT, Setup, mergus, project, shop, worked};

/// The `result` of the `run_finished` of `outcome`, which no other event has.
fn result(outcome: &Outcome) -> Value {
    let events = outcome.events();
    let with: Vec<&Value> = events
        .iter()
        .filter(|event| event.get("result").is_some())
        .collect();
    assert_eq!(with.len(), 1, "{outcome:?}");
    assert_eq!(with[0]["type"], "run_finished");
    with[0]["result"].clone()
}

/// The only member of `result`, which is `name`.
fn member(outcome: &Outcome, name: &str) -> Value {
    let found = result(outcome);
    let members: Vec<&String> = found.as_object().unwrap().keys().collect();
    assert_eq!(members, [name], "{outcome:?}");
    found[name].clone()
}

#[test]
fn mg_req_0265_result_in_run_finished() {
    models_of_ls();
    explained_code();
    explained_model();
    secrets_of_doctor();
    planned();
    absent_elsewhere();
}

fn models_of_ls() {
    let files = shop();
    let models = member(
        &mergus(&files, &["ls", "+gold.sales.fact_sales", "--json"]),
        "models",
    );
    let printed = mergus(&files, &["ls", "+gold.sales.fact_sales"]).stdout;
    let models = models.as_array().unwrap();
    assert_eq!(models.len(), printed.lines().count());
    for (model, line) in models.iter().zip(printed.lines()) {
        assert!(line.starts_with(model["name"].as_str().unwrap()), "{line}");
        let reasons = model["reasons"].as_array().unwrap();
        assert!(!reasons.is_empty());
        for reason in reasons {
            assert!(line.contains(reason.as_str().unwrap()), "{line}: {reason}");
        }
    }
    // An empty list is `[]`.
    let empty = project(&[("code/project.toml", PROJECT)]);
    assert_eq!(
        result(&mergus(&empty, &["ls", "--json"])),
        json!({"models": []})
    );
}

fn explained_code() {
    let files = shop();
    let catalog = member(
        &mergus(&files, &["explain", "MG-1307", "--json"]),
        "catalog",
    );
    let text = include_str!("../../errors/MG-1307.md");
    assert_eq!(catalog, json!({"code": "MG-1307", "text": text}));
}

fn explained_model() {
    let files = shop();
    let model = member(
        &mergus(&files, &["explain", "intermediate.stg_customers", "--json"]),
        "model",
    );
    assert_eq!(model["name"], "intermediate.stg_customers");
    assert!(model["identifier"].as_str().unwrap().starts_with("mdl_"));
    assert_eq!(model["file"], "code/models/staging/stg_customers.sql");
    assert_eq!(model["inputs"], json!(["raw.customers"]));
    assert_eq!(
        model["read_by"],
        json!(["gold.sales.dim_customer", "gold.sales.fact_sales"])
    );
    let options = model["options"].as_array().unwrap();
    let option = |name: &str| {
        let found = options.iter().find(|option| option["name"] == name);
        found.unwrap().clone()
    };
    assert_eq!(
        option("tags"),
        json!({"name": "tags", "list": true, "values": [{
            "value": "\"staging\"",
            "origin": "file",
            "location": {"file": "code/models/staging/stg_customers.model.yaml", "line": 8},
        }]})
    );
    assert_eq!(
        option("run_alone"),
        json!({"name": "run_alone", "list": false,
               "values": [{"value": "false", "origin": "default"}]})
    );
    assert_eq!(
        option("checks"),
        json!({"name": "checks", "list": true, "values": []})
    );
    // In the order printed.
    let printed = mergus(&files, &["explain", "intermediate.stg_customers"]).stdout;
    let names = printed
        .lines()
        .skip_while(|line| *line != "options:")
        .skip(1)
        .map(|line| line.trim().split(' ').next().unwrap());
    assert!(
        options
            .iter()
            .map(|option| option["name"].as_str().unwrap())
            .eq(names)
    );
}

fn secrets_of_doctor() {
    let source = |connection: &str| {
        format!("kind = \"database\"\nengine = \"postgresql\"\nconnection = {connection}\n")
    };
    let files = project(&[
        ("code/project.toml", PROJECT),
        (
            "code/sources/billing.toml",
            &source("{ file = \"billing.txt\" }"),
        ),
        ("code/sources/crm.toml", &source("{ secret = \"crm\" }")),
        ("code/sources/erp.toml", &source("{ secret = \"erp\" }")),
        ("code/sources/web.toml", &source("{ secret = \"web\" }")),
        ("billing.txt", "file-value-Tw5n"),
    ]);
    let keychain = SimKeychain::with_entries([("mergus", "crm", "keychain-value-Hb3k")]);
    let variable = SecretRef::from_name("erp").unwrap().variable();
    let random = SimRandom::new(7);
    let outcome = Setup {
        files: &files,
        cwd: ROOT,
        args: &["doctor", "--json"],
        vars: &[(&variable, "variable-value-Pd8c")],
        random: &random,
        seed: 7,
        terminal: false,
        input: None,
    }
    .run_on(&keychain, &NoInput);
    // MG-REQ-0265.1: a missing secret has its diagnostic, and the result all the same.
    assert_eq!(outcome.of("diagnostic").len(), 1, "{outcome:?}");
    assert_eq!(
        member(&outcome, "secrets"),
        json!([
            {"name": "billing.connection", "origin": "file", "key": "billing.txt"},
            {"name": "crm", "origin": "keychain", "key": "mergus/crm"},
            {"name": "erp", "origin": "environment", "key": variable},
            {"name": "web", "origin": "missing"},
        ])
    );
    // MG-REQ-0265.6: no value, whole or in part.
    for part in ["-value", "Tw5n", "Hb3k", "Pd8c"] {
        assert!(!outcome.stdout.contains(part), "{part}: {outcome:?}");
    }
}

fn planned() {
    let files = shop();
    let outcome = mergus(&files, &["plan", "--json"]);
    let plan = member(&outcome, "plan");
    let plan_id = plan["plan_id"].as_str().unwrap();
    assert_eq!(plan["file"], worked(&format!("plans/{plan_id}.json")));
    for list in ["impacts", "numbered", "raw_off"] {
        assert!(plan[list].is_array(), "{plan}");
    }
    assert_eq!(outcome.of("plan_ready").len(), 1);

    let crm = "kind = \"database\"\nengine = \"postgresql\"\n\
               connection = { secret = \"crm\" }\nraw = false\n[tables.customers]\n";
    let path = Path::new(ROOT).join("code/sources/crm.toml");
    files.write(&path, crm.as_bytes()).unwrap();
    let plan = member(&mergus(&files, &["plan", "--json"]), "plan");
    assert_eq!(plan["raw_off"], json!(["crm"]), "{plan}");
    assert_eq!(plan["raw_retention"], "30d", "{plan}");
}

/// MG-REQ-0265.1 and MG-REQ-0265.6: no `result` when the command stopped before, in another
/// command, or without `--json`.
fn absent_elsewhere() {
    let files = shop();
    for args in [
        &["ls", "nope", "--json"][..],
        &["explain", "nope", "--json"],
        &["validate", "--json"],
        &["ls", "--json", "--nope"],
    ] {
        let outcome = mergus(&files, args);
        for event in outcome.events() {
            assert!(event.get("result").is_none(), "{args:?}: {event}");
        }
    }
    assert!(!mergus(&files, &["ls"]).stdout.contains("result"));
}

//! MG-REQ-0384 through the real binary: the values of a project in standard syntax, the
//! warnings of their deprecated forms, and `migrate --project`, which rewrites them. The test
//! that publishes skips when Menura or the DuckDB extensions are not available and `CI` is
//! unset; in CI it fails instead.

use std::path::{Path, PathBuf};

use mergus_catalog::CatalogStore;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::real::{RealFileSystem, RealProcess};
use mergus_ports::{FileSystem, Process, ProcessCommand};
use serde_json::Value;

use crate::new_rows_run::{can_publish, in_shop, orders_project, shop_source};
use crate::support::{new_project, run, write};

/// What `mergus <args>` printed in `root`, one JSON value per line, and its exit code.
#[cfg(test)]
pub fn mergus(root: &Path, args: &[&str]) -> (Vec<Value>, Option<i32>) {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env: Vec::new(),
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let events = stdout
        .lines()
        .map(|line| serde_json::from_str(line).unwrap());
    (events.collect(), output.code)
}

/// The code, the file, the line and the message of each diagnostic of `events`.
#[cfg(test)]
pub fn found(events: &[Value]) -> Vec<(String, String, u64, String)> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let mut found: Vec<_> = events
        .iter()
        .filter(|event| event["type"] == "diagnostic")
        .map(|event| {
            (
                text(&event["code"]),
                text(&event["location"]["file"]),
                event["location"]["line"].as_u64().unwrap_or(0),
                text(&event["message"]),
            )
        })
        .collect();
    found.sort();
    found
}

/// How many of `events` have a hint with `text`.
#[cfg(test)]
pub fn hinted(events: &[Value], text: &str) -> usize {
    let hints = events.iter().filter_map(|event| event["hint"].as_str());
    hints.filter(|hint| hint.contains(text)).count()
}

/// The code and the line of each diagnostic of `mergus validate --json` in `root`, and its
/// exit code.
#[cfg(test)]
pub fn validated(root: &Path) -> (Vec<(String, u64)>, Option<i32>) {
    let (events, code) = mergus(root, &["validate", "--json"]);
    let places = found(&events).into_iter();
    (
        places.map(|(code, _, line, _)| (code, line)).collect(),
        code,
    )
}

#[cfg(test)]
pub fn read(path: &Path) -> String {
    String::from_utf8(RealFileSystem.read(path).unwrap()).unwrap()
}

/// The fingerprints of the plan `mergus plan` writes in `root`, which it then removes.
#[cfg(test)]
pub fn fingerprints(root: &Path) -> Vec<Value> {
    let (events, code) = mergus(root, &["plan", "--json"]);
    assert_eq!(code, Some(0), "{events:?}");
    let plans = RealFileSystem
        .list_dir(&root.join(".mergus").join("plans"))
        .unwrap();
    assert_eq!(plans.len(), 1, "{plans:?}");
    let plan: Value = serde_json::from_str(&read(&plans[0])).unwrap();
    RealFileSystem.remove_file(&plans[0]).unwrap();
    let steps = plan["steps"].as_array().unwrap().iter();
    let found: Vec<Value> = steps.map(|step| step["fingerprint"].clone()).collect();
    assert!(
        !found.is_empty() && found.iter().all(Value::is_string),
        "{plan}"
    );
    found
}

/// The folder file of the models of `root`.
#[cfg(test)]
pub fn folder(root: &Path) -> PathBuf {
    root.join("models").join("mergus.toml")
}

/// A project with the model `orders`, a source and `text` in its folder file.
#[cfg(test)]
pub fn project(name: &str, text: &str) -> PathBuf {
    let root = new_project(name);
    let models = root.join("models");
    write(&models.join("orders.sql"), "SELECT 1 AS id, 1 AS amount");
    write(&folder(&root), text);
    root
}

const SOURCE: &str = "kind = \"database\" # shop\nengine = \"duckdb\"\n\
                      location = \"shop.duckdb\"\nwindow = \"22:00-06:00\"\n[tables.lines]\n\
                      key = \"id\"\nincremental = \"at\"\noverlap = '90m' # late rows\n\
                      deletes = \"column:gone\"\n";

const NEW_SOURCE: &str = "kind = \"database\" # shop\nengine = \"duckdb\"\n\
                          location = \"shop.duckdb\"\n\
                          window = { start = 22:00:00, end = 06:00:00 }\n[tables.lines]\n\
                          key = \"id\"\nincremental = \"at\"\noverlap = \"90 minutes\" # late rows\n\
                          deletes = { column = \"gone\" }\n";

#[test]
fn mg_req_0384_standard_values() {
    let root = project(
        "standard-values",
        "[orders]\r\nfresh = \"36h\" # sla\r\nwall_time = \"30m\"\r\n",
    );
    let source = root.join("sources").join("shop.toml");
    write(&source, SOURCE);
    let before = fingerprints(&root);
    // Each deprecated value still works, with one warning at its line that shows its new form.
    let (events, code) = mergus(&root, &["validate", "--json"]);
    assert_eq!(code, Some(0), "{events:?}");
    let warned = found(&events);
    let places: Vec<(&str, &str, u64)> = warned
        .iter()
        .map(|(code, file, line, _)| (code.as_str(), file.as_str(), *line))
        .collect();
    assert_eq!(
        places,
        [
            ("MG-0316", "models/mergus.toml", 2),
            ("MG-0316", "models/mergus.toml", 3),
            ("MG-0316", "sources/shop.toml", 4),
            ("MG-0316", "sources/shop.toml", 8),
            ("MG-0316", "sources/shop.toml", 9),
        ]
    );
    assert_eq!(hinted(&events, "Write `"), 5, "{events:?}");
    assert!(
        warned[0].3.contains("write `\"36 hours\"`"),
        "{}",
        warned[0].3
    );

    migrate_rewrites_the_values(&root, &source);
    // The new form means the same: nothing is computed again.
    assert_eq!(fingerprints(&root), before);

    // Any other text is an error that shows the accepted form.
    write(&folder(&root), "[orders]\nfresh = \"6 fortnights\"\n");
    let (events, code) = mergus(&root, &["validate", "--json"]);
    assert_eq!(code, Some(1), "{events:?}");
    let errors = found(&events);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!((errors[0].0.as_str(), errors[0].2), ("MG-0305", 2));
    assert!(
        errors[0].3.contains("`\"1 day 12 hours\"`"),
        "{}",
        errors[0].3
    );
}

/// `--dry-run` writes nothing; `migrate --project` keeps every other byte; again, nothing.
#[cfg(test)]
fn migrate_rewrites_the_values(root: &Path, source: &Path) {
    let changed = |args: &[&str]| {
        let (events, code) = mergus(root, args);
        assert_eq!(code, Some(0), "{events:?}");
        events[0]["changed"].clone()
    };
    let both = serde_json::json!(["models/mergus.toml", "sources/shop.toml"]);
    assert_eq!(
        changed(&["migrate", "--project", "--dry-run", "--json"]),
        both
    );
    assert_eq!(read(source), SOURCE);
    assert_eq!(changed(&["migrate", "--project", "--json"]), both);
    assert_eq!(read(source), NEW_SOURCE);
    assert_eq!(
        read(&folder(root)),
        "[orders]\r\nfresh = \"36 hours\" # sla\r\nwall_time = \"30 minutes\"\r\n"
    );
    let none = serde_json::json!([]);
    assert_eq!(changed(&["migrate", "--project", "--json"]), none);
    assert_eq!(validated(root), (Vec::new(), Some(0)));
}

/// The published manifest of `root`.
#[cfg(test)]
pub fn manifest(root: &Path) -> MergusManifest {
    let catalog = CatalogStore::local(&RealFileSystem, &root.join("gold"));
    let id = catalog.latest("prod").unwrap().expect("a manifest");
    serde_json::from_slice(&catalog.read_manifest(&id).unwrap()).unwrap()
}

/// A project that publishes `gold.sales.orders`, from the source rows `insert` adds, and `text`
/// in the folder file of the model.
#[cfg(test)]
pub fn published(name: &str, insert: &str, text: &str) -> PathBuf {
    let root = orders_project(name);
    shop_source(&root, "key = \"order_id\"\n");
    in_shop(
        &root,
        &[
            "CREATE TABLE orders (order_id BIGINT, amount BIGINT)",
            insert,
        ],
    );
    let file = root
        .join("models")
        .join("gold")
        .join("sales")
        .join("mergus.toml");
    write(&file, text);
    root
}

#[test]
fn mg_req_0384_fresh_in_the_manifest_keeps_its_form() {
    if !can_publish() {
        return;
    }
    let text = "[orders]\nfresh = \"1 day 12 hours\"\n";
    let root = published("fresh-interval", "INSERT INTO orders VALUES (1, 10)", text);
    let (events, code, stderr) = run(&root, &[]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let written = serde_json::to_value(manifest(&root)).unwrap().to_string();
    assert!(written.contains("\"fresh\":\"36h\""), "{written}");
}

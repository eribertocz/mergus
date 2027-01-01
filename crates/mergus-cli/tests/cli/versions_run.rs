//! MG-REQ-0552 and MG-REQ-0680.5: `mergus versions` and `mergus preview --at`, with the real binary
//! on a real store. The test skips when the DuckDB extensions are not cached and cannot be
//! downloaded and `CI` is unset; in CI it fails instead.

#![cfg(test)]

use std::path::Path;

use mergus_ports::real::{RealEnvironment, RealFileSystem};
use mergus_ports::{Environment as _, FileSystem as _, quote_identifier, sql};
use mergus_sim::WrittenModel;
use serde_json::{Value, json};

use crate::new_rows_run::succeeded;
use crate::support::{
    declare, has_extensions, mergus, new_project, published_in, said, store_of, write,
};

/// What `mergus <args> --json` gives in `root`.
fn result(root: &Path, args: &[&str]) -> Value {
    let all = [args, &["--json"]].concat();
    let (events, code, stderr) = mergus(root, &all);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    events.last().unwrap()["result"].clone()
}

/// The code and the message of the one error `mergus <args> --json` gives in `root`.
fn refused(root: &Path, args: &[&str]) -> (String, String) {
    let all = [args, &["--json"]].concat();
    let (events, code, stderr) = mergus(root, &all);
    assert_eq!(code, Some(1), "{events:?}\n{stderr}");
    let error = events.iter().find(|event| event["severity"] == "error");
    let error = error.unwrap();
    let text = |key: &str| error[key].as_str().unwrap().to_owned();
    (text("code"), text("message"))
}

// size: one store over two runs, each of its versions listed and read
#[test]
fn mg_req_0552_the_versions_of_two_runs_are_listed_and_read() {
    if !has_extensions() {
        return;
    }
    let root = new_project("versions");
    let (seed, id) = ("raw.seed__codes", ["id: int64"]);
    declare(
        &root,
        &[
            WrittenModel::external(seed, &id),
            WrittenModel::sql(
                "intermediate.codes",
                &[seed],
                &id,
                "SELECT id FROM seed__codes",
            ),
            WrittenModel::sql(
                "gold.sales.sold",
                &["intermediate.codes"],
                &id,
                "SELECT id FROM codes",
            ),
        ],
    );
    assert_eq!(result(&root, &["versions"])["versions"], json!([]));
    let first = succeeded(&root);
    let run_id = first[0]["run_id"].as_str().unwrap();

    let versions = result(&root, &["versions"])["versions"].clone();
    let versions = versions.as_array().unwrap().clone();
    let account = RealEnvironment.account().unwrap();
    for version in &versions {
        assert_eq!(version["by"], account.as_str(), "{version}");
        assert_eq!(version["run_id"], run_id, "{version}");
    }
    let reasons: Vec<&str> = versions
        .iter()
        .map(|version| version["reason"].as_str().unwrap())
        .collect();
    assert_eq!(reasons[0], "publication", "{reasons:?}");
    assert!(reasons.contains(&"load of raw.seed__codes"), "{reasons:?}");
    let published = versions[0]["number"].to_string();

    write(&root.join("code/seeds").join("codes.csv"), "id\n9\n");
    succeeded(&root);
    let of_seed = result(&root, &["versions", seed, "--limit", "1"]);
    let of_seed = of_seed["versions"].as_array().unwrap().clone();
    assert_eq!(of_seed.len(), 1);
    assert_eq!(of_seed[0]["reason"], "load of raw.seed__codes");
    let of_gold = result(&root, &["versions", "gold.sales.sold"]);
    assert_eq!(of_gold["versions"].as_array().unwrap().len(), 2);

    // The model with its code of now, on the rows of then; nothing is published.
    write(
        &root.join("code/models").join("codes.sql"),
        "SELECT id * 10 AS id FROM seed__codes",
    );
    let before = RealFileSystem.list_dir(&published_in(&root)).unwrap().len();
    let rows = |args: &[&str]| result(&root, args)["preview"].clone();
    let now = rows(&["preview", "intermediate.codes"]);
    assert_eq!(now["untrusted_rows"], json!([[{ "text": "90" }]]));
    assert_eq!(now.get("version"), None);
    let then = rows(&["preview", "intermediate.codes", "--at", &published]);
    assert_eq!(
        then["untrusted_rows"],
        json!([[{ "text": "70" }], [{ "text": "80" }]])
    );
    assert_eq!(then["version"], versions[0]);
    let at = versions[0]["committed_at"].as_str().unwrap();
    let (human, code, _) = said(&root, &["preview", "gold.sales.sold", "--at", &published]);
    assert_eq!(code, Some(0));
    assert!(
        human.contains(&format!("on version {published} of the store, of {at}")),
        "{human}"
    );
    assert!(human.contains("\n7\n8\n"), "{human}");
    let after = RealFileSystem.list_dir(&published_in(&root)).unwrap().len();
    assert_eq!(before, after);

    // Neither a version that never was, nor a text that names none.
    let preview = |at| refused(&root, &["preview", "intermediate.codes", "--at", at]);
    let (code, message) = preview("9999");
    assert_eq!(code, "MG-0518");
    assert!(
        message.contains("no version `9999`: the oldest one kept is 1, of "),
        "{message}"
    );
    assert_eq!(preview("2001-02-03").0, "MG-0518");
    assert_eq!(preview("yesterday").0, "MG-1301");

    // A person's own table in the store is a version of another program.
    let (mut session, store) = store_of(&root);
    let store = quote_identifier(&store);
    let made = sql!("CREATE TABLE {store}.main.notes (id INTEGER)", store);
    session.execute(&made, &[]).unwrap();
    let (human, ..) = said(&root, &["versions", "--limit", "1"]);
    assert!(human.contains("written by another program"), "{human}");

    // When a model has an error, a person looks for a version before it.
    let model = root.join("code/models").join("codes.sql");
    write(&model, "SELECT nothing FROM seed__codes");
    assert_eq!(refused(&root, &["validate"]).0, "MG-0661");
    let listed = result(&root, &["versions", "gold.sales.sold"]);
    assert_eq!(listed["versions"], of_gold["versions"]);
}

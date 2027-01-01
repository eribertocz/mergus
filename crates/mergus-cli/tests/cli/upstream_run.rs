//! MG-REQ-0717: a run of some models never computes one from a stale input, and MG-REQ-0712:
//! `plan` and `ls changed` know the results a run would find, with the real binary on real
//! DuckDB files. The tests skip when the DuckDB extensions are not cached and cannot be
//! downloaded and `CI` is unset; in CI they fail instead. No test needs Menura: a run that
//! cannot publish keeps its results in work.

use std::path::{Path, PathBuf};

use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, quote_identifier, sql};
use mergus_sim::WrittenModel;
use serde_json::Value;

use crate::new_rows_run::{computed, in_shop, orders_project, shop_source, succeeded};
use crate::polars_inputs_run::{model, project, refused, result, rows};
use crate::support::{declare, has_extensions, mergus, new_project, work_of, write};

/// The events of `mergus <args> --json` in `root`, which succeeds.
#[cfg(test)]
fn ok(root: &Path, args: &[&str]) -> Vec<Value> {
    let mut all = args.to_vec();
    all.push("--json");
    let (events, code, stderr) = mergus(root, &all);
    assert_eq!(code, Some(0), "{args:?}: {events:?}\n{stderr}");
    events
}

/// The events of `mergus <args> --json` in `root`, whose steps succeed: without Menura it stops
/// when it publishes, with the code of a program that is not there, its results in work.
#[cfg(test)]
fn stepped(root: &Path, args: &[&str]) -> Vec<Value> {
    let mut all = args.to_vec();
    all.push("--json");
    let (events, code, stderr) = mergus(root, &all);
    let errors = events.iter().filter(|event| event["severity"] == "error");
    let errors: Vec<&Value> = errors.map(|event| &event["code"]).collect();
    let stopped = code == Some(1) && errors == ["MG-0206"];
    assert!(code == Some(0) || stopped, "{args:?}: {events:?}\n{stderr}");
    events
}

/// The models `mergus ls changed` lists in `root`.
#[cfg(test)]
fn changed(root: &Path) -> Vec<String> {
    let models = result(root, &["ls", "changed"])["models"].clone();
    let models = models.as_array().unwrap().iter();
    models
        .map(|model| model["name"].as_str().unwrap().to_owned())
        .collect()
}

/// `a`, `b` that reads it, `c` that reads `b`, and `apart`, none of them published.
#[cfg(test)]
fn chain(name: &str) -> Option<PathBuf> {
    let root = has_extensions().then(|| new_project(name))?;
    let ids = |table: &str, inputs: &[&str], sql: &str| {
        WrittenModel::sql(
            &format!("intermediate.{table}"),
            inputs,
            &["id: int32"],
            sql,
        )
    };
    declare(
        &root,
        &[
            ids("a", &[], "SELECT 1 AS id"),
            ids("b", &["intermediate.a"], "SELECT id + 1 AS id FROM a"),
            ids("c", &["intermediate.b"], "SELECT id + 1 AS id FROM b"),
            ids("apart", &[], "SELECT 9 AS id"),
        ],
    );
    Some(root)
}

#[test]
fn mg_req_0717_a_left_out_model_is_read_from_its_result() {
    let Some(root) = chain("upstream-read") else {
        return;
    };
    succeeded(&root);
    // A run of another model keeps the results of these (MG-REQ-0707.2).
    ok(&root, &["run", "intermediate.apart"]);
    model(&root, "b.sql", "SELECT id + 10 AS id FROM a");
    let events = ok(&root, &["run", "intermediate.b"]);
    assert_eq!(computed(&events), ["intermediate.b"]);
    assert_eq!(rows(&root, &events, "intermediate.b"), [["11"]]);
    // Nothing is left to compute but the reader of `b`.
    assert!(computed(&ok(&root, &["run", "intermediate.b"])).is_empty());
    assert_eq!(changed(&root), ["intermediate.c"]);
}

#[test]
fn mg_req_0717_an_unpublished_model_without_a_result_is_computed_too() {
    let Some(root) = chain("upstream-computed") else {
        return;
    };
    succeeded(&root);
    model(&root, "a.sql", "SELECT 5 AS id");
    let text =
        "`intermediate.a` is computed too: `intermediate.c` needs it and it has no current result";
    let events = ok(&root, &["run", "intermediate.c"]);
    assert_eq!(
        computed(&events),
        ["intermediate.a", "intermediate.b", "intermediate.c"]
    );
    assert_eq!(rows(&root, &events, "intermediate.c"), [["7"]]);
    model(&root, "a.sql", "SELECT 6 AS id");
    for args in [&["plan", "intermediate.c"][..], &["run", "intermediate.c"]] {
        let shown = printed(&root, args);
        assert!(shown.contains(text), "{args:?}: {shown}");
        assert!(
            !shown.contains("`intermediate.c` is computed too"),
            "{shown}"
        );
    }
}

/// What `mergus <args>` prints for a person in `root`.
#[cfg(test)]
fn printed(root: &Path, args: &[&str]) -> String {
    use mergus_ports::real::RealProcess;
    use mergus_ports::{Process, ProcessCommand};
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env: Vec::new(),
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    assert_eq!(output.code, Some(0), "{args:?}: {output:?}");
    [output.stdout, output.stderr]
        .map(|bytes| String::from_utf8(bytes).unwrap())
        .concat()
}

/// The published `gold.sales.orders`, which reads `raw.orders`, and `after`, which reads both.
#[cfg(test)]
fn published(name: &str) -> Option<PathBuf> {
    let root = has_extensions().then(|| orders_project(name))?;
    shop_source(&root, "key = \"order_id\"\n");
    let shop = [
        "CREATE TABLE orders (order_id BIGINT, amount BIGINT)",
        "INSERT INTO orders VALUES (1, 10), (2, 20)",
    ];
    in_shop(&root, &shop);
    let inputs = ["orders: gold.sales.orders", "loaded: raw.orders"];
    let after = "SELECT count(*) AS total FROM orders JOIN loaded USING (order_id)";
    let after = WrittenModel::sql("intermediate.after", &inputs, &["total: int64"], after);
    declare(&root, &[after]);
    stepped(&root, &["run"]);
    Some(root)
}

/// Whether `found` is the one refusal of `after` because of `orders`.
#[cfg(test)]
fn assert_stale(found: &[(String, String)]) {
    assert_eq!(found.len(), 1, "{found:?}");
    let (code, message) = &found[0];
    assert_eq!(code, "MG-0720", "{message}");
    for part in [
        "`gold.sales.orders`",
        "no result at hand",
        "`+intermediate.after`",
    ] {
        assert!(message.contains(part), "{message}");
    }
}

#[test]
fn mg_req_0717_a_published_model_without_a_result_stops_the_run() {
    let Some(root) = published("upstream-published") else {
        return;
    };
    let text = "SELECT count(*) + 1 AS total FROM orders JOIN loaded USING (order_id)";
    model(&root, "after.sql", text);
    let events = stepped(&root, &["run", "intermediate.after"]);
    assert_eq!(computed(&events), ["intermediate.after"]);
    assert_eq!(rows(&root, &events, "intermediate.after"), [["3"]]);

    let gold = "SELECT order_id, amount + 1 AS amount FROM stg_orders";
    model(&root, "orders.sql", gold);
    assert_stale(&refused(&root, &["run", "intermediate.after"]));
    // `plan` says so and goes on.
    let planned = ok(&root, &["plan", "intermediate.after"]);
    let warned = planned
        .iter()
        .any(|event| event["code"] == "MG-0720" && event["severity"] == "warning");
    assert!(warned, "{planned:?}");
}

#[test]
fn mg_req_0717_a_result_deleted_from_work_is_read_from_the_store() {
    let Some(root) = published("upstream-deleted") else {
        return;
    };
    let work = work_of(&root).join("candidates");
    RealFileSystem.remove_dir_all(&work).unwrap();
    model(
        &root,
        "after.sql",
        "SELECT count(*) + 5 AS total FROM orders",
    );
    let events = ok(&root, &["run", "intermediate.after"]);
    assert_eq!(computed(&events), ["intermediate.after"]);
}

/// The fingerprint of a published model is the one after the extractions of the run
/// (MG-REQ-0711.2): new rows in a raw table both read make its result old.
#[test]
fn mg_req_0717_rows_extracted_by_the_run_make_a_result_stale() {
    let Some(root) = published("upstream-new-row") else {
        return;
    };
    assert!(computed(&stepped(&root, &["run", "intermediate.after"])).is_empty());
    in_shop(&root, &["INSERT INTO orders VALUES (3, 30)"]);
    // A model selected alone loads nothing (MG-REQ-0757.1), so that nothing changed for it.
    assert!(computed(&stepped(&root, &["run", "intermediate.after"])).is_empty());
    ok(&root, &["load"]);
    assert_stale(&refused(&root, &["run", "intermediate.after"]));
}

#[test]
fn mg_req_0717_a_polars_model_reads_a_left_out_one_in_the_same_way() {
    let Some(root) = project("upstream-polars") else {
        return;
    };
    let lazy = |more: u8| {
        format!("def lazy(a):\n    return a.select(a.collect_schema().names()[0]).head({more})\n")
    };
    let (id, a) = (["id: int32"], ["intermediate.a"]);
    let after = "SELECT id + 1 AS id FROM lazy";
    declare(
        &root,
        &[
            WrittenModel::sql("intermediate.a", &[], &id, "SELECT 1 AS id"),
            WrittenModel::python("intermediate.lazy", &a, &id, ("lazy", &lazy(1))),
            WrittenModel::sql("intermediate.after", &["intermediate.lazy"], &id, after),
        ],
    );
    succeeded(&root);
    model(&root, "lazy.py", &lazy(2));
    let events = ok(&root, &["run", "intermediate.lazy"]);
    assert_eq!(computed(&events), ["intermediate.lazy"]);
    assert_eq!(rows(&root, &events, "intermediate.lazy"), [["1"]]);
    model(&root, "after.sql", "SELECT id + 2 AS id FROM lazy");
    let events = ok(&root, &["run", "intermediate.after"]);
    assert_eq!(computed(&events), ["intermediate.after"]);
    assert_eq!(rows(&root, &events, "intermediate.after"), [["3"]]);
    model(&root, "a.sql", "SELECT 4 AS id");
    let events = ok(&root, &["run", "intermediate.after"]);
    assert_eq!(
        computed(&events),
        ["intermediate.a", "intermediate.after", "intermediate.lazy"]
    );
    assert_eq!(rows(&root, &events, "intermediate.after"), [["6"]]);
}

/// The model, action and reason of each step `events` planned.
#[cfg(test)]
fn decisions(events: &[Value]) -> Vec<[String; 3]> {
    let ready = events.iter().find(|event| event["type"] == "plan_ready");
    let steps = ready.unwrap()["steps"].as_array().unwrap().iter();
    let text = |step: &Value, key: &str| step[key].as_str().unwrap().to_owned();
    steps
        .map(|step| ["model", "action", "reason"].map(|key| text(step, key)))
        .collect()
}

#[test]
fn mg_req_0712_plan_knows_the_results_a_run_would_find() {
    let Some(root) = chain("plan-results") else {
        return;
    };
    assert_eq!(
        changed(&root),
        ["a", "apart", "b", "c"].map(|it| format!("intermediate.{it}"))
    );
    let skipped: [&dyn Fn(); 3] = [&|| (), &|| (), &|| {
        model(&root, "b.sql", "SELECT id + 3 AS id FROM a")
    }];
    for (change, computed_then) in skipped.iter().zip([4, 0, 2]) {
        change();
        let planned = ok(&root, &["plan"]);
        let listed = changed(&root);
        let events = succeeded(&root);
        assert_eq!(decisions(&planned), decisions(&events));
        assert_eq!(listed, computed(&events));
        assert_eq!(listed.len(), computed_then);
    }
    // Planning deletes nothing.
    assert!(changed(&root).is_empty());
    assert!(computed(&succeeded(&root)).is_empty());
}

#[test]
fn mg_req_0680_a_seed_has_the_same_columns_in_a_preview_as_in_a_run() {
    if !has_extensions() {
        return;
    }
    let root = new_project("seed-columns");
    write(
        &root.join("code/seeds").join("codes.csv"),
        "id,label\n7,x\n",
    );
    let toml = String::from_utf8(
        RealFileSystem
            .read(&root.join("code/project.toml"))
            .unwrap(),
    )
    .unwrap();
    let declared = toml.replace("id = \"BIGINT\"", "id = \"BIGINT\", label = \"VARCHAR\"");
    write(&root.join("code/project.toml"), &declared);
    let columns = ["id: int64", "label: string"];
    let all = |name: &str, input: &str| {
        let local = quote_identifier(input.rsplit('.').next().unwrap());
        let sql = sql!("SELECT * FROM {local}", local);
        WrittenModel::sql(name, &[input], &columns, sql.as_str())
    };
    declare(
        &root,
        &[
            WrittenModel::external("raw.seed__codes", &columns),
            all("intermediate.a", "raw.seed__codes"),
            all("intermediate.b", "intermediate.a"),
        ],
    );
    let events = succeeded(&root);
    assert_eq!(rows(&root, &events, "intermediate.b"), [["7", "x"]]);
    for name in ["intermediate.a", "intermediate.b"] {
        let shown = result(&root, &["preview", name]);
        let text = shown.to_string();
        assert!(!text.contains("_load_id"), "{name}: {text}");
        assert!(text.contains("label"), "{name}: {text}");
    }
}

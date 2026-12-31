//! MG-REQ-0465: a load of 600,000 rows killed in the middle, whose source changes before the
//! next run, loses no change, with the real binary on real DuckDB files. On Linux, where the
//! shell kills the binary once it has written some chunks. The test skips when the DuckDB
//! extensions are not cached and cannot be downloaded, and `CI` is unset; in CI it fails
//! instead.

#![cfg(test)]

use std::path::Path;

use mergus_ports::real::RealProcess;
use mergus_ports::{Process, ProcessCommand};

use crate::new_rows_run::{COLUMNS, in_shop, shop_source};
use crate::support::{declare, has_extensions, mergus, new_project, run, texts, work_of};
use mergus_sim::WrittenModel;

/// Starts a run and kills it once the work folder, the first argument, has a part of the load. It
/// fails when the run ends before.
const KILLED: &str = r#"
"$0" run --json > killed.log 2>&1 &
run=$!
until grep -rqE --include=load.json '"read":[1-9]' "$1" 2> /dev/null; do
  kill -0 $run || exit 1
  sleep 0.02
done
kill -9 $run
wait $run
[ $? -eq 137 ]
"#;

/// The rows of the model `ends`: the first and the last order, with their amounts, and the
/// number of orders.
fn ends(root: &Path) -> Vec<Vec<Option<String>>> {
    let (events, code, stderr) = run(root, &[]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let (events, code, stderr) = mergus(root, &["preview", "intermediate.ends", "--json"]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    texts(&events.last().unwrap()["result"]["preview"])
}

#[test]
fn mg_req_0465_change_during_a_killed_load_is_not_lost() {
    if !has_extensions() {
        return;
    }
    let root = new_project("killed-load");
    shop_source(&root, "key = \"order_id\"\nincremental = \"updated_at\"\n");
    let sql = "SELECT order_id, amount, (SELECT count(*) FROM orders) AS total \
                FROM orders WHERE order_id IN (0, 599999) ORDER BY order_id";
    let columns = [COLUMNS[0], COLUMNS[1], "total: int64"];
    declare(
        &root,
        &[
            WrittenModel::external("raw.orders", &COLUMNS),
            WrittenModel::sql("intermediate.ends", &["raw.orders"], &columns, sql),
        ],
    );
    in_shop(
        &root,
        &[
            "CREATE TABLE orders (order_id BIGINT, amount BIGINT, updated_at TIMESTAMP)",
            "INSERT INTO orders SELECT range, 1, TIMESTAMP '2026-01-01' FROM range(600000)",
        ],
    );
    let work = work_of(&root).display().to_string();
    let killed = ProcessCommand {
        program: "sh".to_owned(),
        args: ["-c", KILLED, env!("CARGO_BIN_EXE_mergus"), &work]
            .map(str::to_owned)
            .to_vec(),
        current_dir: Some(root.clone()),
        env: Vec::new(),
        clear_env: false,
    };
    let killed = RealProcess.run(&killed).unwrap();
    assert_eq!(killed.code, Some(0), "the run was not killed: {killed:?}");
    in_shop(
        &root,
        &[
            "UPDATE orders SET amount = 7, updated_at = TIMESTAMP '2026-01-03' \
             WHERE order_id = 0",
            "UPDATE orders SET amount = 7, updated_at = TIMESTAMP '2026-01-05' \
             WHERE order_id = 599999",
        ],
    );
    let row = |id: &str, amount: &str| [id, amount, "600000"].map(|cell| Some(cell.to_owned()));
    // The load resumed reads the last row, and the next one the first, read before the kill.
    assert_eq!(ends(&root), [row("0", "1"), row("599999", "7")]);
    assert_eq!(ends(&root), [row("0", "7"), row("599999", "7")]);
}

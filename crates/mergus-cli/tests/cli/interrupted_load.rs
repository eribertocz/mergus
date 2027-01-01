//! MG-REQ-0465: a load of 600,000 rows killed in the middle, whose source changes before the
//! next run, loses no change, with the real binary on real DuckDB files. On Linux, where the
//! shell kills the binary once it has written some chunks. The test skips when the DuckDB
//! extensions are not cached and cannot be downloaded, and `CI` is unset; in CI it fails
//! instead. And MG-REQ-0734.4: the command after a run that was killed goes on at once.

#![cfg(test)]

use std::path::Path;

use mergus_ports::real::{RealFileSystem, RealProcess};
use mergus_ports::{FileSystem as _, Process, ProcessCommand};

use crate::new_rows_run::{COLUMNS, in_shop, shop_source};
use crate::support::{
    declare, has_extensions, mergus, new_project, published_in, run, said, texts, work_of,
};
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

/// Runs `mergus run` in `root` and kills it in the middle of its load.
fn kill_a_run(root: &Path) {
    let work = work_of(root).display().to_string();
    let killed = ProcessCommand {
        program: "sh".to_owned(),
        args: ["-c", KILLED, env!("CARGO_BIN_EXE_mergus"), &work]
            .map(str::to_owned)
            .to_vec(),
        current_dir: Some(root.to_path_buf()),
        env: Vec::new(),
        clear_env: false,
    };
    let killed = RealProcess.run(&killed).unwrap();
    assert_eq!(killed.code, Some(0), "the run was not killed: {killed:?}");
}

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
    kill_a_run(&root);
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

/// A run that is killed leaves its lease. The next command that writes takes it at once, whether
/// another one began meanwhile or not, and nothing of the run is left after it.
#[test]
fn mg_req_0734_4_the_command_after_a_killed_run_goes_on_at_once() {
    if !has_extensions() {
        return;
    }
    let root = new_project("killed-lease");
    shop_source(&root, "key = \"order_id\"\nincremental = \"updated_at\"\n");
    let total = "SELECT count(*) AS total FROM orders";
    declare(
        &root,
        &[
            WrittenModel::external("raw.orders", &COLUMNS),
            WrittenModel::sql(
                "gold.sales.counted",
                &["raw.orders"],
                &["total: int64"],
                total,
            ),
        ],
    );
    in_shop(
        &root,
        &["CREATE TABLE orders (order_id BIGINT, amount BIGINT, updated_at TIMESTAMP)"],
    );
    let lease = published_in(&root).join("catalog/envs/prod/.lease");
    let first = "INSERT INTO orders SELECT range, 1, TIMESTAMP '2026-01-01' FROM range(600000)";
    let second = "INSERT INTO orders SELECT range, 1, TIMESTAMP '2026-01-02' FROM range(600000)";
    for (rows, next) in [(first, "load"), (second, "run")] {
        in_shop(&root, &["DELETE FROM orders", rows]);
        kill_a_run(&root);
        assert!(RealFileSystem.exists(&lease).unwrap());
        // It begins a run of its own, which cleans what dead ones left.
        mergus(&root, &["preview", "gold.sales.counted", "--json"]);
        let (human, code, stderr) = said(&root, &[next]);
        assert_eq!(code, Some(0), "{human}\n{stderr}");
        if next == "load" {
            assert_eq!(human, "load: loaded raw.orders, raw.seed__codes\n");
        }
        assert!(!RealFileSystem.exists(&lease).unwrap());
    }
    let (events, code, stderr) = run(&root, &[]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let left = RealFileSystem
        .list_dir(&work_of(&root).join("runs"))
        .unwrap();
    assert!(left.is_empty(), "{left:?}");
}

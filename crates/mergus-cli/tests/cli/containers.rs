//! MG-REQ-0107: the end-to-end tests with containers. The nightly workflow starts a
//! PostgreSQL container and gives its connection string in `MERGUS_E2E_POSTGRES`; without
//! the variable the tests are skipped. `psql` fills the database, as its owner would, and the
//! real binary extracts it.

#[cfg(test)]
mod locks;
#[cfg(test)]
mod refused;
#[cfg(test)]
pub(crate) mod store;
#[cfg(test)]
mod transaction;

use std::path::Path;

use mergus_ports::real::{RealEnvironment, RealProcess};
use mergus_ports::{Environment, Process, ProcessCommand};
use mergus_security::SecretRef;
use serde_json::Value;

use crate::support::{declare, new_project, write};
use mergus_sim::WrittenModel;

/// The variable that holds the connection string of the container.
const POSTGRES: &str = "MERGUS_E2E_POSTGRES";

const SOURCE: &str = "kind = \"database\"\nengine = \"postgresql\"\n\
                      connection = { secret = \"shop\" }\n\n\
                      [tables.mergus_e2e_orders]\nkey = \"order_id\"\n\
                      incremental = \"updated_at\"\ndeletes = \"none\"\n";

/// The orders above an amount.
const MODEL: &str = "SELECT order_id, amount FROM mergus_e2e_orders WHERE amount > ";

/// Runs `program` in `root` with `args` and the variables `env`, and returns what it printed.
#[cfg(test)]
fn output(root: &Path, program: &str, args: &[&str], env: Vec<(String, String)>) -> String {
    let command = ProcessCommand {
        program: program.to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env,
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.code, Some(0), "{program}: {stdout}\n{stderr}");
    stdout
}

/// Runs the project at `root` and returns the rows its model gave.
#[cfg(test)]
fn rows(root: &Path, connection: &str) -> Value {
    let secret = SecretRef::from_name("shop").unwrap().variable();
    let env = vec![(secret, connection.to_owned())];
    let printed = output(root, env!("CARGO_BIN_EXE_mergus"), &["run", "--json"], env);
    assert!(!printed.contains(connection), "a secret was printed");
    let events = printed
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let mut finished = events.filter(|event| event["type"] == "step_finished");
    finished.next().unwrap()["rows"].clone()
}

// size: one server, from its container to the model that reads it
#[test]
fn mg_req_0107_postgresql_container_to_model() {
    let Some(connection) = RealEnvironment.var(POSTGRES) else {
        return;
    };
    let root = new_project("containers");
    write(&root.join("code/sources").join("shop.toml"), SOURCE);
    let raw = "raw.mergus_e2e_orders";
    let columns = ["order_id: int64", "amount: decimal(9,2)"];
    declare(&root, &[WrittenModel::external(raw, &columns)]);
    let model = |least: &str| {
        let sql = format!("{MODEL}{least}");
        declare(
            &root,
            &[WrittenModel::sql(
                "intermediate.orders",
                &[raw],
                &columns,
                &sql,
            )],
        );
    };
    model("1");
    let psql = |sql: &str| {
        let args = [
            "--no-psqlrc",
            "--set=ON_ERROR_STOP=1",
            "--command",
            sql,
            &connection,
        ];
        output(&root, "psql", &args, Vec::new())
    };
    psql("DROP TABLE IF EXISTS mergus_e2e_orders");
    psql(
        "CREATE TABLE mergus_e2e_orders (order_id BIGINT PRIMARY KEY, amount NUMERIC(9, 2), \
         updated_at TIMESTAMP NOT NULL)",
    );
    psql(
        "INSERT INTO mergus_e2e_orders VALUES (1, 10.5, '2026-01-01T00:00:00'), \
         (2, 1, '2026-01-02T00:00:00'), (3, NULL, '2026-01-03T00:00:00')",
    );
    assert_eq!(rows(&root, &connection), 1);
    // The second run extracts the row added and the row changed. The model changes too: a run
    // skips one whose code has a result.
    model("2");
    psql("INSERT INTO mergus_e2e_orders VALUES (4, 7, '2026-02-01T00:00:00')");
    psql(
        "UPDATE mergus_e2e_orders SET amount = 3, updated_at = '2026-02-02T00:00:00' \
         WHERE order_id = 2",
    );
    assert_eq!(rows(&root, &connection), 3);
}

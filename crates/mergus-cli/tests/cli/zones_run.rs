//! MG-REQ-0605: a query on instants with a time zone gives the same on every machine: with the
//! real binary, two time zones of the host, no network and no cached extension.

#![cfg(test)]

use std::path::{Path, PathBuf};

use mergus_ports::real::{RealFileSystem, RealProcess};
use mergus_ports::{FileSystem, Process, ProcessCommand};
use serde_json::{Value, json};

use crate::new_rows_run::{can_publish, orders_project};
use crate::support::{new_project, texts, write};

/// The time zones of the host the binary runs with: one behind UTC and one ahead, so that
/// their days differ.
const HOSTS: [&str; 2] = ["America/Lima", "Asia/Tokyo"];

/// Two instants around the start of summer time in Madrid, and what each query on them gives.
const SQL: &str = "\
WITH found AS (
SELECT unnest([TIMESTAMPTZ '2026-03-29 00:30:00+00', TIMESTAMPTZ '2026-03-29 03:30:00+02']) AS moment
)
SELECT moment, moment AT TIME ZONE 'Europe/Madrid' AS madrid, date_trunc('day', moment) AS day,
  extract('hour' FROM moment) AS hour, moment + INTERVAL 1 DAY AS tomorrow,
  CAST('2026-07-01 00:00:00' AS TIMESTAMPTZ) AS read,
  strftime(moment, '%H:%M') AS shown
FROM found ORDER BY moment
";

/// The rows of [`SQL`], whatever the machine.
const ROWS: [[&str; 7]; 2] = [
    [
        "2026-03-29 00:30:00+00",
        "2026-03-29 01:30:00",
        "2026-03-29 00:00:00+00",
        "0",
        "2026-03-30 00:30:00+00",
        "2026-07-01 00:00:00+00",
        "00:30",
    ],
    [
        "2026-03-29 01:30:00+00",
        "2026-03-29 03:30:00",
        "2026-03-29 00:00:00+00",
        "1",
        "2026-03-30 01:30:00+00",
        "2026-07-01 00:00:00+00",
        "01:30",
    ],
];

/// The events of `mergus <args>` in `root` on a host of the zone `host`, its exit code and its
/// standard error. With an empty `cache`, no extension is cached and no network is reached.
fn mergus(
    root: &Path,
    (host, cache): (&str, Option<&Path>),
    args: &[&str],
) -> (Vec<Value>, Option<i32>, String) {
    let mut env = vec![("TZ".to_owned(), host.to_owned())];
    if let Some(cache) = cache {
        for name in ["XDG_CACHE_HOME", "HOME", "LOCALAPPDATA"] {
            env.push((name.to_owned(), cache.display().to_string()));
        }
        // Nothing listens on port 1.
        for name in ["HTTPS_PROXY", "HTTP_PROXY", "https_proxy", "http_proxy"] {
            env.push((name.to_owned(), "http://127.0.0.1:1".to_owned()));
        }
    }
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env,
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let events = String::from_utf8(output.stdout).unwrap();
    let events = events
        .lines()
        .map(|line| serde_json::from_str(line).unwrap());
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    (events.collect(), output.code, stderr)
}

/// A new project without any zone, whose model `instants` is [`SQL`], and an empty cache.
fn project(name: &str) -> (PathBuf, PathBuf) {
    let root = new_project(name);
    write(&root.join("code/project.toml"), "name = \"sales\"\n");
    RealFileSystem
        .remove_dir_all(&root.join("code/seeds"))
        .unwrap();
    write(&root.join("code/models").join("instants.sql"), SQL);
    let cache = root.join("..").join("cache");
    RealFileSystem.create_dir_all(&cache).unwrap();
    (root, cache)
}

#[test]
fn mg_req_0605_time_zones_work_in_utc() {
    for host in HOSTS {
        let (root, cache) = project("zones");
        let on = (host, Some(cache.as_path()));
        for args in [
            &["validate", "--json"][..],
            &["plan", "--json"],
            &["run", "--json"],
        ] {
            let (events, code, stderr) = mergus(&root, on, args);
            assert_eq!(code, Some(0), "{host} {args:?}: {events:?}\n{stderr}");
        }
        // The result of the run, then a preview that computes it itself.
        for step in [None, Some("found")] {
            let mut args = vec!["preview", "instants", "--json"];
            args.extend(step.map(|_| ["--step", "found"]).into_iter().flatten());
            let (events, code, stderr) = mergus(&root, on, &args);
            assert_eq!(code, Some(0), "{host}: {events:?}\n{stderr}");
            let rows = texts(&events.last().unwrap()["result"]["preview"]);
            let expected: Value = match step {
                None => json!(ROWS),
                Some(_) => json!(ROWS.map(|row| [row[0]])),
            };
            assert_eq!(json!(rows), expected, "{host}");
        }
    }
}

/// The tests of a model read its candidate in UTC too.
#[test]
fn mg_req_0605_the_tests_of_a_model_work_in_utc() {
    if !can_publish() {
        return;
    }
    let root = orders_project("zones-checks");
    let gold = crate::new_rows_run::gold_model(&root);
    write(
        &gold,
        "SELECT id AS order_id, 1 AS amount, TIMESTAMPTZ '2026-03-29 01:30:00+00' AS moment FROM raw.seed__codes",
    );
    RealFileSystem
        .remove_file(&root.join("code/models").join("stg_orders.sql"))
        .unwrap();
    write(
        &gold.with_file_name("mergus.toml"),
        "[orders.checks]\nexpect = [\n  \
         \"strftime(moment, '%Y-%m-%d %H:%M') = '2026-03-29 01:30'\",\n  \
         \"moment AT TIME ZONE 'Europe/Madrid' = TIMESTAMP '2026-03-29 03:30:00'\",\n  \
         \"date_trunc('day', moment) = TIMESTAMPTZ '2026-03-29 00:00:00+00'\",\n]\n",
    );
    for host in HOSTS {
        let (events, code, stderr) = mergus(&root, (host, None), &["run", "--json"]);
        assert_eq!(code, Some(0), "{host}: {events:?}\n{stderr}");
        let passed = events
            .iter()
            .filter(|event| event["type"] == "quality_result" && event["status"] == "passed");
        assert_eq!(passed.count(), 3, "{events:?}");
        // The next host computes it again.
        write(
            &gold,
            "SELECT id AS order_id, 1 AS amount, TIMESTAMPTZ '2026-03-29 01:30:00+00' AS moment FROM raw.seed__codes WHERE true",
        );
    }
}

/// A query DuckDB cannot prepare is an error of the model, never of the project's files.
#[test]
fn mg_req_0605_a_query_duckdb_cannot_prepare_is_an_error_of_the_model() {
    let (root, cache) = project("zones-unprepared");
    let model = root.join("code/models").join("instants.sql");
    for sql in [
        "SELECT TIMESTAMP '2026-01-01 00:00:00' AT TIME ZONE 'Europe/Madrit' AS moment",
        "SELECT CAST('x' AS TIMESTAMPTZ) AS moment",
        "SELECT TIMESTAMPTZ 'nothing' AS moment",
        "SELECT st_point(1, 2) AS moment",
        "SELECT unknown_function(1) AS moment",
        "SELECT * FROM (SELECT 1 AS a) PIVOT (sum(a) FOR b IN (1))",
    ] {
        write(&model, sql);
        let (events, code, stderr) = mergus(&root, (HOSTS[0], Some(&cache)), &["run", "--json"]);
        assert_eq!(code, Some(1), "{sql}: {events:?}\n{stderr}");
        let errors: Vec<&Value> = events
            .iter()
            .filter(|event| event["type"] == "diagnostic" && event["severity"] == "error")
            .collect();
        assert_eq!(errors.len(), 1, "{sql}: {events:?}");
        let code = errors[0]["code"].as_str().unwrap();
        assert!(["MG-0601", "MG-0708"].contains(&code), "{sql}: {events:?}");
        let message = errors[0]["message"].as_str().unwrap();
        let place = match code {
            "MG-0601" => "`code/models/instants.sql`",
            _ => "`instants`",
        };
        assert!(message.contains(place), "{sql}: {message}");
    }
}

/// The text of the project cannot change the zone of the session: neither a step nor a macro.
#[test]
fn mg_req_0605_the_text_of_a_project_cannot_change_the_zone() {
    let (root, cache) = project("zones-set");
    let on = (HOSTS[1], Some(cache.as_path()));
    let (model, macros) = (
        root.join("code/models").join("instants.sql"),
        root.join("code/macros").join("zone.sql"),
    );
    let set = "SET TimeZone = 'Asia/Tokyo'";
    write(&model, &format!("{set}; {SQL}"));
    let (events, code, _) = mergus(&root, on, &["run", "--json"]);
    assert_eq!(code, Some(1), "{events:?}");
    write(&model, SQL);
    write(&macros, &format!("{set};\nCREATE MACRO one() AS 1;\n"));
    let (events, code, _) = mergus(&root, on, &["run", "--json"]);
    assert_eq!(code, Some(1), "{events:?}");
    write(
        &macros,
        "CREATE MACRO zone() AS current_setting('TimeZone');\n",
    );
    write(
        &model,
        "SELECT zone() AS zone, current_setting('Calendar') AS calendar",
    );
    let (events, code, stderr) = mergus(&root, on, &["preview", "instants", "--json"]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let rows = texts(&events.last().unwrap()["result"]["preview"]);
    assert_eq!(json!(rows), json!([["UTC", "gregorian"]]));
}

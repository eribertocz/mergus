//! MG-REQ-0605: a query on instants with a time zone gives the same on every machine: with the
//! real binary, two time zones of the host, no network and no cached extension.

#![cfg(test)]

use std::path::{Path, PathBuf};

use mergus_ports::real::{RealFileSystem, RealProcess};
use mergus_ports::{FileSystem, Process, ProcessCommand};
use mergus_sim::WrittenModel;
use serde_json::{Value, json};

use crate::support::{declare, has_extensions, new_project, texts, write};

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

/// The model whose code is [`SQL`].
const INSTANTS: &str = "intermediate.instants";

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
    let columns = [
        "moment: timestamptz",
        "madrid: timestamp",
        "day: timestamptz",
        "hour: int64",
        "tomorrow: timestamptz",
        "read: timestamptz",
        "shown: string",
    ];
    declare(&root, &[WrittenModel::sql(INSTANTS, &[], &columns, SQL)]);
    let cache = root.join("..").join("cache");
    RealFileSystem.create_dir_all(&cache).unwrap();
    (root, cache)
}

#[test]
fn mg_req_0605_time_zones_work_in_utc() {
    for host in HOSTS {
        let (root, cache) = project("zones");
        let on = (host, Some(cache.as_path()));
        // A run stores its result, which needs the extension of the store; without a store, no
        // other command needs one.
        let run = has_extensions().then_some(((host, None), &["run", "--json"][..]));
        let stored = run.map_or(on, |(on, _)| on);
        let others = [&["validate", "--json"][..], &["plan", "--json"]].map(|args| (on, args));
        for (on, args) in others.into_iter().chain(run) {
            let (events, code, stderr) = mergus(&root, on, args);
            assert_eq!(code, Some(0), "{host} {args:?}: {events:?}\n{stderr}");
        }
        // The result of the run, then a preview that computes it itself.
        for step in [None, Some("found")] {
            let mut args = vec!["preview", INSTANTS, "--json"];
            args.extend(step.map(|_| ["--step", "found"]).into_iter().flatten());
            let (events, code, stderr) = mergus(&root, stored, &args);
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

/// A query DuckDB cannot prepare is an error of the model, never of the project's files.
#[test]
fn mg_req_0605_a_query_duckdb_cannot_prepare_is_an_error_of_the_model() {
    let (root, cache) = project("zones-unprepared");
    let columns = ["moment: timestamptz"];
    for sql in [
        "SELECT TIMESTAMP '2026-01-01 00:00:00' AT TIME ZONE 'Europe/Madrit' AS moment",
        "SELECT CAST('x' AS TIMESTAMPTZ) AS moment",
        "SELECT TIMESTAMPTZ 'nothing' AS moment",
        "SELECT st_point(1, 2) AS moment",
        "SELECT unknown_function(1) AS moment",
        "SELECT * FROM (SELECT 1 AS a) PIVOT (sum(a) FOR b IN (1))",
    ] {
        declare(&root, &[WrittenModel::sql(INSTANTS, &[], &columns, sql)]);
        let (events, code, stderr) = mergus(&root, (HOSTS[0], Some(&cache)), &["run", "--json"]);
        assert_eq!(code, Some(1), "{sql}: {events:?}\n{stderr}");
        let errors: Vec<&Value> = events
            .iter()
            .filter(|event| event["type"] == "diagnostic" && event["severity"] == "error")
            .collect();
        assert_eq!(errors.len(), 1, "{sql}: {events:?}");
        let code = errors[0]["code"].as_str().unwrap();
        assert!(["MG-0661", "MG-0708"].contains(&code), "{sql}: {events:?}");
        let message = errors[0]["message"].as_str().unwrap();
        let place = match code {
            "MG-0661" => "`code/models/instants.sql`",
            _ => "intermediate.instants",
        };
        assert!(message.contains(place), "{sql}: {message}");
    }
}

/// The code of a model cannot change the zone of the session.
#[test]
fn mg_req_0605_the_text_of_a_project_cannot_change_the_zone() {
    let (root, cache) = project("zones-set");
    let on = (HOSTS[1], Some(cache.as_path()));
    let model = root.join("code/models").join("instants.sql");
    write(&model, &format!("SET TimeZone = 'Asia/Tokyo'; {SQL}"));
    let (events, code, _) = mergus(&root, on, &["run", "--json"]);
    assert_eq!(code, Some(1), "{events:?}");
    let zone = "SELECT strftime(TIMESTAMPTZ '2026-01-01 00:00:00+00', '%H:%M %Z') AS zone";
    declare(
        &root,
        &[WrittenModel::sql(INSTANTS, &[], &["zone: string"], zone)],
    );
    let (events, code, stderr) = mergus(&root, on, &["preview", INSTANTS, "--json"]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let rows = texts(&events.last().unwrap()["result"]["preview"]);
    assert_eq!(json!(rows), json!([["00:00 UTC"]]));
}

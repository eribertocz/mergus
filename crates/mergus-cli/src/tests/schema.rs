//! MG-REQ-0263 and MG-REQ-1348: `mergus schema` and the `mergus_cli` contract.

use mergus_contracts::generated::mergus_cli_v1::{ArgumentKind, ArgumentType, MergusCli};
use mergus_contracts::{Contract, validate};
use serde_json::Value;

use mergus_ports::FileSystem as _;

use super::{PROJECT, mergus, project};

/// Every command of the binary, sorted by name.
const COMMANDS: [&str; 40] = [
    "add source",
    "audit",
    "audit verify",
    "backfill",
    "backup verify",
    "catalog move",
    "catalog open",
    "declare",
    "dev",
    "diff",
    "doctor",
    "explain",
    "fmt",
    "init",
    "lineage",
    "load",
    "ls",
    "mv",
    "new model",
    "plan",
    "preview",
    "promote",
    "python install",
    "python remove",
    "python status",
    "rollback",
    "run",
    "run status",
    "schedule",
    "schedule pause",
    "schedule resume",
    "schedule status",
    "schema",
    "secret set",
    "status",
    "test",
    "ui",
    "validate",
    "versions",
    "why",
];

/// The document `mergus <args>` prints, after checking it is alone on standard output.
fn document(args: &[&str]) -> Value {
    let outcome = mergus(&project(&[("code/project.toml", PROJECT)]), args);
    assert_eq!(outcome.exit, 0, "{args:?}: {outcome:?}");
    assert_eq!(outcome.stderr, "", "{args:?}");
    assert_eq!(outcome.stdout.lines().count(), 1, "{args:?}: {outcome:?}");
    serde_json::from_str(&outcome.stdout).unwrap()
}

fn names(document: &Value) -> Vec<String> {
    document["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|command| command["name"].as_str().unwrap().to_owned())
        .collect()
}

/// The command `name` of `document`.
fn command<'a>(document: &'a Value, name: &str) -> &'a Value {
    let commands = document["commands"].as_array().unwrap();
    let mut named = commands.iter().filter(|command| command["name"] == name);
    named.next().unwrap()
}

fn argument<'a>(command: &'a Value, name: &str) -> &'a Value {
    command["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|argument| argument["name"] == name)
        .unwrap_or_else(|| panic!("{} has no argument {name}", command["name"]))
}

#[test]
fn mg_req_0263_schema_describes_every_command() {
    let all = document(&["schema", "--all"]);
    assert_eq!(names(&all), COMMANDS);
    for (index, name) in COMMANDS.iter().enumerate() {
        let mut args = vec!["schema"];
        args.extend(name.split(' '));
        let one = document(&args);
        assert_eq!(names(&one), [*name]);
        assert_eq!(one["commands"][0], all["commands"][index], "{name}");
        let command = &one["commands"][0];
        assert!(!command["summary"].as_str().unwrap().is_empty());
        let codes = command["exit_codes"].as_array().unwrap();
        assert!(codes.contains(&Value::from(0)) && codes.contains(&Value::from(1)));
        for global in ["--json", "--quiet", "--verbose"] {
            assert_eq!(argument(command, global)["kind"], "flag", "{name}");
        }
    }
    let new_model = command(&all, "new model");
    assert_eq!(argument(new_model, "name")["kind"], "positional");
    assert_eq!(argument(new_model, "name")["required"], true);
    assert_eq!(argument(new_model, "--gold")["kind"], "option");
    assert_eq!(argument(new_model, "--py")["type"], "boolean");
    let init = command(&all, "init");
    assert_eq!(argument(init, "--data")["default"], "warehouse/data");
    assert_eq!(argument(init, "--files")["default"], "files");
    let encrypted = &argument(init, "--encrypted")["values"];
    assert_eq!(encrypted, &serde_json::json!(["true", "false"]));
    let to = &argument(command(&all, "catalog move"), "--to")["values"];
    assert_eq!(to, &serde_json::json!(["postgres", "sqlite"]));
    let schema = command(&all, "schema");
    assert_eq!(
        argument(schema, "command")["values"],
        serde_json::json!(COMMANDS.as_slice())
    );

    for args in [
        &["schema", "nope"][..],
        &["schema"],
        &["schema", "--all", "init"],
    ] {
        let outcome = mergus(&project(&[]), args);
        assert_eq!(outcome.exit, 1, "{args:?}: {outcome:?}");
        assert!(outcome.stderr.starts_with("error[MG-1301]"), "{outcome:?}");
    }
}

#[test]
fn mg_req_0263_schema_describes_selections_and_settings() {
    let all = document(&["schema", "--all"]);
    let plan = command(&all, "plan");
    assert_eq!(argument(plan, "selection")["type"], "selection");
    assert_eq!(argument(plan, "selection")["repeatable"], true);
    assert_eq!(argument(plan, "--exclude")["type"], "selection");
    assert_eq!(argument(plan, "--max-parallel")["type"], "integer");
    assert_eq!(argument(plan, "--max-parallel")["default"], "4");
    // MG-REQ-0680: the step is optional, and the rows shown have a default.
    let preview = command(&all, "preview");
    assert_eq!(argument(preview, "model")["required"], true);
    assert_eq!(argument(preview, "--step")["required"], false);
    assert_eq!(argument(preview, "--limit")["type"], "integer");
    assert_eq!(argument(preview, "--limit")["default"], "100");
    assert_eq!(argument(preview, "--offset")["default"], "0");
    let explain = command(&all, "explain");
    assert_eq!(argument(explain, "argument")["required"], true);
}

#[test]
fn mg_req_0710_schema_describes_run_and_backfill() {
    let all = document(&["schema", "--all"]);
    let run = command(&all, "run");
    let backfill = command(&all, "backfill");
    for command in [run, backfill] {
        for option in [
            "--max-parallel",
            "--max-wall-time",
            "--max-rows-written",
            "--max-bytes-scanned",
            "--idempotency-key",
        ] {
            assert_eq!(argument(command, option)["kind"], "option", "{option}");
        }
        let codes = command["exit_codes"].as_array().unwrap();
        assert!(codes.contains(&Value::from(7)));
    }
    assert_eq!(argument(run, "selection")["type"], "selection");
    assert_eq!(argument(backfill, "model")["required"], true);
    assert_eq!(argument(backfill, "--from")["required"], true);
    assert_eq!(argument(backfill, "--to")["required"], false);
    // MG-REQ-1316.1: `run status` is a command of its own.
    let status = command(&all, "run status");
    assert_eq!(
        status["summary"],
        "Show how a run goes, or wait for its end."
    );
    assert_eq!(status["exit_codes"], serde_json::json!([0, 1, 3, 7, 10]));
    assert_eq!(
        (&status["json"], &status["dry_run"]),
        (&Value::from(true), &Value::from(false))
    );
    assert_eq!(argument(status, "run_id")["kind"], "positional");
    assert_eq!(argument(status, "--wait")["kind"], "flag");
    assert_eq!(argument(status, "--timeout")["default"], "10m");
    assert_eq!(argument(status, "--env")["kind"], "option");
    for keyed in [
        "add source",
        "init",
        "new model",
        "promote",
        "rollback",
        "schedule pause",
    ] {
        let command = command(&all, keyed);
        assert_eq!(argument(command, "--idempotency-key")["kind"], "option");
    }
}

#[test]
fn mg_req_1430_schema_describes_ui() {
    let all = document(&["schema", "--all"]);
    let ui = command(&all, "ui");
    assert_eq!(ui["name"], "ui");
    assert_eq!(argument(ui, "--port")["type"], "integer");
    assert_eq!(argument(ui, "--no-open")["type"], "boolean");
    // The languages of the interface are the folders of `locales/`.
    let languages = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales");
    let mut found: Vec<String> = mergus_ports::real::RealFileSystem
        .list_dir(&languages)
        .unwrap()
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    found.sort();
    assert_eq!(argument(ui, "--lang")["values"], serde_json::json!(found));
}

#[test]
fn mg_req_1348_cli_schema_document() {
    let all = document(&["schema", "--all"]);
    assert_eq!(all, document(&["schema", "--all", "--json"]));
    let one = document(&["--json", "schema", "new", "model"]);
    assert_eq!(one["commands"][0], *command(&all, "new model"));
    assert_eq!(one["mergus_version"], all["mergus_version"]);
    let typed: MergusCli = serde_json::from_value(all.clone()).unwrap();
    assert_eq!(validate(&typed).unwrap().value(), &all);
    assert_eq!(all["contract"], MergusCli::NAME);
    assert_eq!(MergusCli::NAME, "mergus_cli");
    assert_eq!(MergusCli::SEMANTIC_VERSION, "1.0.0");
    assert_eq!(all["contract_version"], 1);
    assert_eq!(all["mergus_version"], env!("CARGO_PKG_VERSION"));
    let mut sorted = names(&all);
    sorted.sort();
    assert_eq!(names(&all), sorted);
    for command in &typed.commands {
        assert_eq!(
            command.dry_run,
            [
                "add source",
                "catalog move",
                "declare",
                "fmt",
                "init",
                "load",
                "mv",
                "new model",
                "promote",
                "rollback",
                "secret set"
            ]
            .contains(&command.name.as_str())
        );
        assert_eq!(command.json, command.name != "schema");
        for argument in &command.arguments {
            let dashed = argument.name.starts_with("--");
            assert_eq!(
                dashed,
                argument.kind != ArgumentKind::Positional,
                "{argument:?}"
            );
            assert_eq!(
                argument.kind == ArgumentKind::Flag,
                argument.r#type == ArgumentType::Boolean,
                "{argument:?}"
            );
        }
    }
}

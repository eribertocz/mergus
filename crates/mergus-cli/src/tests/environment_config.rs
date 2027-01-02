//! MG-REQ-1206: the environments of `code/project.toml` and `--env`, which need no database.

use mergus_sim::{SimFileSystem, SimRandom};
use serde_json::Value;

use super::{Outcome, ROOT, Setup, project};

/// Runs `mergus <args>` on `files`, with no database.
fn command(files: &SimFileSystem, args: &[&str]) -> Outcome {
    let random = SimRandom::new(5);
    Setup {
        files,
        cwd: ROOT,
        args,
        vars: &[],
        random: &random,
        seed: 5,
        terminal: false,
        input: None,
    }
    .run()
}

/// The codes of the diagnostics of `outcome`.
fn codes(outcome: &Outcome) -> Vec<Value> {
    outcome
        .of("diagnostic")
        .iter()
        .map(|diagnostic| diagnostic["code"].clone())
        .collect()
}

#[test]
fn mg_req_1206_environment_overrides() {
    let toml = "name = \"sales\"\n[warehouse]\nlocation = \"/srv/gold\"\n\
                [environments.staging]\nwarehouse = { location = \"/srv/st\" }\n\
                [environments.dev-ana]\n";
    let files = project(&[("code/project.toml", toml)]);

    // `--env` selects a declared environment, `prod` by default; every event names it.
    let staging = command(&files, &["validate", "--env", "staging", "--json"]);
    assert_eq!(staging.exit, 0, "{staging:?}");
    assert_eq!(staging.of("run_started")[0]["environment"], "staging");
    let default = command(&files, &["validate", "--json"]);
    assert_eq!(default.exit, 0, "{default:?}");
    assert_eq!(default.of("run_started")[0]["environment"], "prod");
    let prod = command(&files, &["ls", "--env", "prod", "--json"]);
    assert_eq!(prod.exit, 0, "{prod:?}");
    for name in [
        "validate", "ls", "plan", "run", "backfill", "doctor", "explain",
    ] {
        let schema = command(&files, &["schema", name]);
        assert!(schema.stdout.contains("\"--env\""), "{name}: {schema:?}");
    }

    // An undeclared name stops the command, naming the closest declared one.
    let typo = command(&files, &["validate", "--env", "stagin", "--json"]);
    assert_eq!(codes(&typo), ["MG-1201"], "{typo:?}");
    let message = typo.of("diagnostic")[0]["message"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(message.contains("`staging`"), "{message}");
    assert_eq!(typo.exit, 1, "{typo:?}");
    assert_eq!(
        codes(&command(&files, &["ls", "--env", "qa", "--json"])),
        ["MG-1201"]
    );
}

/// MG-REQ-1206.1: an environment holds only `warehouse` and `parameters`, and its name
/// is checked, as any key of MG-REQ-0316 is.
#[test]
fn mg_req_1206_environment_keys_are_checked() {
    let unknown_key = "name = \"sales\"\nunknown = 1\n";
    let expected = codes(&command(
        &project(&[("code/project.toml", unknown_key)]),
        &["validate", "--json"],
    ));
    for bad in [
        "name = \"sales\"\n[environments.staging]\noperations = { detail_days = 7 }\n",
        "name = \"sales\"\n[environments.staging.warehouse]\nprofile = \"local\"\n",
        "name = \"sales\"\n[environments.Staging.warehouse]\nlocation = \"/g\"\n",
    ] {
        let outcome = command(
            &project(&[("code/project.toml", bad)]),
            &["validate", "--json"],
        );
        assert_eq!(outcome.exit, 1, "{bad}: {outcome:?}");
        assert!(!codes(&outcome).is_empty(), "{bad}: {outcome:?}");
        assert!(
            codes(&outcome).iter().all(|code| expected.contains(code)),
            "{bad}: {outcome:?}"
        );
    }
}

//! MG-REQ-1004: `mergus doctor` shows where each secret reference resolves, never its value.

use mergus_ports::CancelToken;
use mergus_security::SecretRef;
use mergus_sim::{DatabaseFaults, SimDatabase, SimKeychain, SimProcess, SimRandom};

use super::{NoInput, Outcome, PROJECT, ROOT, Setup, project};

/// The environment variable of the secret `name`, as `mergus-security` names it.
fn variable(name: &str) -> String {
    SecretRef::from_name(name).unwrap().variable()
}

/// The value of the variable of the secret `erp`.
const FROM_ENVIRONMENT: &str = "pg-env-Qx7v";

/// The value of the keychain entry `mergus/crm`.
const FROM_KEYCHAIN: &str = "pg-keychain-Zr4w";

/// Runs `mergus <args>` on a project of four sources: `erp` uses the secrets `erp` and
/// `erp_replica`, `crm` and `billing` both use the secret `crm`, `local` is a DuckDB file.
/// `erp` is in the environment, `crm` in the keychain, and `erp_replica`
/// in the environment only when `replica` is true.
fn doctor(args: &[&str], replica: bool) -> Outcome {
    let files = project(&[
        ("code/project.toml", PROJECT),
        (
            "code/sources/erp.toml",
            "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"erp\" }\nreplica = { secret = \"erp_replica\" }\n",
        ),
        (
            "code/sources/crm.toml",
            "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"crm\" }\n",
        ),
        (
            "code/sources/billing.toml",
            "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"crm\" }\n",
        ),
        (
            "code/sources/local.toml",
            "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"data/local.duckdb\"\n",
        ),
    ]);
    let keychain = SimKeychain::with_entries([("mergus", "crm", FROM_KEYCHAIN)]);
    let (erp, erp_replica) = (variable("erp"), variable("erp_replica"));
    let mut vars = vec![(erp.as_str(), FROM_ENVIRONMENT)];
    if replica {
        vars.push((erp_replica.as_str(), "pg-replica-Kd2m"));
    }
    let random = SimRandom::new(7);
    Setup {
        files: &files,
        cwd: ROOT,
        args,
        vars: &vars,
        random: &random,
        seed: 7,
        terminal: false,
        input: None,
    }
    .run_on(&keychain, &NoInput)
}

/// The lines of the secret references `outcome` shows: those of the settings, before them, end
/// with their origin in parentheses (MG-REQ-1309).
fn secrets(outcome: &Outcome) -> String {
    let lines = outcome.stdout.split_inclusive('\n');
    lines.skip_while(|line| line.ends_with(")\n")).collect()
}

/// Fails when `outcome` shows a value, or any part of one (MG-REQ-1004.2).
fn assert_no_value(outcome: &Outcome) {
    for value in [FROM_ENVIRONMENT, FROM_KEYCHAIN, "pg-replica-Kd2m"] {
        for part in [value, &value[..6], &value[value.len() - 4..]] {
            assert!(!outcome.stdout.contains(part), "{part}: {outcome:?}");
            assert!(!outcome.stderr.contains(part), "{part}: {outcome:?}");
        }
    }
}

#[test]
fn mg_req_1004_doctor_shows_secret_origin() {
    every_reference_once_with_its_origin();
    missing_reference_is_an_error();
    events_of_a_read_command();
}

fn every_reference_once_with_its_origin() {
    // MG-REQ-1004.1: every reference once, sorted by name, with the link that answered.
    let found = doctor(&["doctor"], true);
    assert_eq!(found.exit, 0, "{found:?}");
    assert_eq!(
        secrets(&found),
        format!(
            "crm: keychain mergus/crm\nerp: environment {}\nerp_replica: environment {}\n",
            variable("erp"),
            variable("erp_replica")
        )
    );
    assert_eq!(found.stderr, "");
    assert_no_value(&found);
}

fn missing_reference_is_an_error() {
    // MG-REQ-1004.3: a missing reference is an error `MG-1003` whose fix is `secret set`.
    let missing = doctor(&["doctor"], false);
    assert_eq!(missing.exit, 1, "{missing:?}");
    assert_eq!(
        secrets(&missing),
        format!(
            "crm: keychain mergus/crm\nerp: environment {}\nerp_replica: missing\n",
            variable("erp")
        )
    );
    assert!(
        missing.stderr.starts_with("error[MG-1003]"),
        "{}",
        missing.stderr
    );
    assert!(
        missing.stderr.contains("mergus secret set erp_replica"),
        "{}",
        missing.stderr
    );
    assert_no_value(&missing);
}

fn events_of_a_read_command() {
    // MG-REQ-1004.4: the events of the read commands, each missing reference a diagnostic.
    let json = doctor(&["doctor", "--json"], false);
    assert_eq!(json.exit, 1, "{json:?}");
    let kinds: Vec<String> = json
        .events()
        .iter()
        .map(|event| event["type"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(kinds, ["run_started", "diagnostic", "run_finished"]);
    let diagnostic = &json.of("diagnostic")[0];
    assert_eq!(diagnostic["code"], "MG-1003");
    assert_eq!(diagnostic["severity"], "error");
    let message = diagnostic["message"].as_str().unwrap();
    assert!(
        message.contains("{ secret = \"erp_replica\" }")
            && message.contains(&variable("erp_replica"))
            && message.contains("service `mergus`"),
        "{message}"
    );
    let hint = diagnostic["hint"].as_str().unwrap();
    assert!(hint.contains("`mergus secret set erp_replica`"), "{hint}");
    assert_eq!(
        diagnostic["next"],
        serde_json::json!([["mergus", "secret", "set", "erp_replica"]])
    );
    assert_eq!(json.of("run_finished")[0]["exit_code"], 1);
    assert_no_value(&json);

    // It changes nothing, so it takes no `--dry-run`.
    let dry = doctor(&["doctor", "--dry-run"], true);
    assert_eq!(dry.exit, 1, "{dry:?}");
    assert!(dry.stdout.is_empty(), "{dry:?}");
}

/// Runs `mergus doctor` on a project whose source `erp` pseudonymizes a column, with
/// `pii_key` in the keychain when `key` is true.
fn doctor_pii(key: bool) -> Outcome {
    let entries: &[_] = if key {
        &[("mergus", "pii_key", "0123456789abcdef0123456789abcdef")]
    } else {
        &[]
    };
    doctor_decided("\"pseudonymize\"", &["doctor"], entries)
}

/// Runs `args` on a project whose source `erp` decides `decision` for a column, and which
/// declares the environment `dev-ana`, with `entries` in the keychain.
fn doctor_decided(decision: &str, args: &[&str], entries: &[(&str, &str, &str)]) -> Outcome {
    let configuration = format!("{PROJECT}\n[environments.dev-ana]\n");
    let source = format!(
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"data/erp.duckdb\"\n\n\
         [tables.customers]\nkey = \"id\"\n\n[pii]\n\"customers.email\" = {decision}\n",
    );
    let files = project(&[
        ("code/project.toml", configuration.as_str()),
        ("code/sources/erp.toml", source.as_str()),
    ]);
    let keychain = SimKeychain::with_entries(entries.to_vec());
    let random = SimRandom::new(7);
    Setup {
        files: &files,
        cwd: ROOT,
        args,
        vars: &[],
        random: &random,
        seed: 7,
        terminal: false,
        input: None,
    }
    .run_on(&keychain, &NoInput)
}

/// MG-REQ-1033.4: a `dev-*` environment lists `pii_key_dev`, which `allow` needs too, and
/// never `pii_key`.
#[test]
fn mg_req_1033_4_doctor_lists_the_dev_key() {
    let allow = "{ allow = true, reason = \"needed\" }";
    let dev = ["doctor", "--env", "dev-ana"];
    let both = [
        ("mergus", "pii_key", "0123456789abcdef0123456789abcdef"),
        ("mergus", "pii_key_dev", "fedcba9876543210fedcba9876543210"),
    ];
    for decision in [allow, "\"pseudonymize\""] {
        let found = doctor_decided(decision, &dev, &both);
        assert_eq!(found.exit, 0, "{found:?}");
        assert_eq!(
            secrets(&found),
            "pii_key_dev: keychain mergus/pii_key_dev\n"
        );
        let missing = doctor_decided(decision, &dev, &both[..1]);
        assert_eq!(missing.exit, 1, "{missing:?}");
        assert_eq!(secrets(&missing), "pii_key_dev: missing\n");
        assert!(
            missing.stderr.starts_with("error[MG-1003]")
                && missing.stderr.contains("mergus secret set pii_key_dev"),
            "{}",
            missing.stderr
        );
    }
    let prod = doctor_decided(allow, &["doctor"], &both);
    assert!(!prod.stdout.contains("pii_key"), "{prod:?}");
}

#[test]
fn mg_req_1033_doctor_lists_pii_key() {
    // MG-REQ-1033.1: a project that pseudonymizes lists `pii_key` with its origin.
    let found = doctor_pii(true);
    assert_eq!(found.exit, 0, "{found:?}");
    assert_eq!(secrets(&found), "pii_key: keychain mergus/pii_key\n");
    assert!(!found.stdout.contains("0123456789abcdef"));
    let missing = doctor_pii(false);
    assert_eq!(missing.exit, 1, "{missing:?}");
    assert_eq!(secrets(&missing), "pii_key: missing\n");
    assert!(
        missing.stderr.starts_with("error[MG-1003]")
            && missing.stderr.contains("mergus secret set pii_key"),
        "{}",
        missing.stderr
    );
}

// size: one report, whole, before and after a model needs Python
/// A project with a `.py` model on a machine that cannot confine its child: `doctor` reports
/// what a run would stop with (MG-REQ-0688.5).
#[test]
fn mg_req_0688_doctor_reports_a_machine_that_cannot_confine() {
    let outcome = |models: &[(&str, &str)], able: bool| {
        let mut entries = vec![("code/project.toml", PROJECT)];
        entries.extend(models);
        let files = project(&entries);
        let random = SimRandom::new(7);
        let process = SimProcess::new();
        if !able {
            process.cannot_confine("Landlock is not available");
        }
        Setup {
            files: &files,
            cwd: ROOT,
            args: &["doctor"],
            vars: &[],
            random: &random,
            seed: 7,
            terminal: false,
            input: None,
        }
        .run_with_process(
            &SimDatabase::new(7, DatabaseFaults::default()),
            &process,
            CancelToken::new(),
        )
    };
    let sql = [
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\ncolumns: {id: int32}\n",
        ),
        ("code/models/orders.sql", "SELECT 1 AS id\n"),
    ];
    let python = [
        (
            "code/models/totals.model.yaml",
            "pauta: 1\nname: intermediate.totals\ninputs: {orders: intermediate.orders}\n\
         code: {python: {file: totals.py, function: totals}}\ncolumns: {id: int32}\n",
        ),
        (
            "code/models/totals.py",
            "def totals(orders):\n    return orders\n",
        ),
    ];
    let both = [sql, python].concat();
    let found = outcome(&both, false);
    assert_eq!(found.exit, 1, "{found:?}");
    assert!(found.stderr.starts_with("error[MG-0649]"), "{found:?}");
    assert!(
        found.stderr.contains("Landlock is not available"),
        "{found:?}"
    );
    assert_eq!(outcome(&both, true).exit, 0);
    // A project without Python needs no confinement.
    assert_eq!(outcome(&sql, false).exit, 0);
}

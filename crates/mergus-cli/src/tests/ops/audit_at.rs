//! MG-REQ-1123: `mergus audit <table> --at <time>` on the command line.

use mergus_catalog::{ManifestId, Publication, Rollback, Sealed, parse_rfc3339, seal};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_sim::{ClockFaults, SimClock, SimFileSystem, SimRandom};
use serde_json::{Value, json};

use crate::tests::{Outcome, ROOT, Setup, project};

/// The gold of `prod`.
const GOLD: &str = "/srv/gold";

/// The first manifest of `prod`, published at 10:00 and named again by the rollback.
const FIRST: &str = "00f067aa0ba902b7a3ce929d0e0e4736";

/// The second manifest of `prod`, published at 12:00 and withdrawn at 13:00.
const SECOND: &str = "11f067aa0ba902b7a3ce929d0e0e4736";

/// The manifest `id` of `prod`, published at `published_at` after `previous`, whose table
/// `gold.sales.orders` is at `version`.
fn manifest(id: &str, published_at: &str, previous: Option<&Sealed>, version: &str) -> Sealed {
    let manifest: MergusManifest = serde_json::from_value(json!({
        "contract": "mergus_manifest", "contract_version": 1,
        "manifest_id": id, "environment": "prod",
        "previous_manifest_id": previous.map(|sealed| sealed.manifest_id().to_string()),
        "schema_document_id": {"origin": "ducklake:prod", "snapshot": version},
        "state_document_id": {"origin": "ducklake:prod", "snapshot": version},
        "published_at": published_at, "readable_until": "2026-11-29T20:00:00.000Z",
        "catalogs": [{"engine": "ducklake", "location": GOLD, "snapshot_id": version}],
        "tables": [{
            "name": "gold.sales.orders", "physical": format!("orders__{version}"), "level": "A",
            "engine": "ducklake", "location": GOLD, "encrypted": false, "live": false,
            "freshness": {"fresh": "1h"}, "data_version": version,
            "pin": {"kind": "ducklake_snapshot", "snapshot_id": version},
            "quality": {"status": "passed", "passed": 1, "warned": 0, "failed": 0},
            "health": {"status": "healthy"},
        }],
        "model_hash": "sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
        "run_id": "0af7651916cd43dd8448eb211c80319c", "mergus_version": "0.8.0", "hash": "",
    }))
    .unwrap();
    seal(manifest, previous.map(Sealed::hash)).unwrap()
}

/// A project whose `prod` published [`FIRST`] at 10:00 and [`SECOND`] at 12:00, then rolled
/// back to [`FIRST`] at 13:00, withdrawing [`SECOND`].
fn files() -> SimFileSystem {
    let files = project(&[
        (
            "code/project.toml",
            "name = \"sales\"\n[warehouse]\nlocation = \"/srv/gold\"\n",
        ),
        (
            "code/models/gold/sales/orders.model.yaml",
            "pauta: 1\nname: gold.sales.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/gold/sales/orders.sql", "SELECT 1 AS id"),
    ]);
    let clock = SimClock::new(
        1,
        parse_rfc3339("2026-11-22T13:00:00Z").unwrap(),
        ClockFaults::default(),
    );
    let catalog = crate::tests::store_of(&files);
    // A catalog written by this binary carries its state version (MG-REQ-1541.1).
    catalog.mark_state().unwrap();
    let first = manifest(FIRST, "2026-11-22T10:00:00.000Z", None, "1");
    let second = manifest(SECOND, "2026-11-22T12:00:00.000Z", Some(&first), "2");
    for (sealed, at) in [
        (&first, "2026-11-22T10:00:00Z"),
        (&second, "2026-11-22T12:00:00Z"),
    ] {
        let publication = Publication {
            schema: Some(b"{}"),
            state: b"{}",
            manifest: sealed,
            moved_at: parse_rfc3339(at).unwrap(),
            clock: &clock,
        };
        catalog.publish(&publication).unwrap();
    }
    let withdrawn = [ManifestId::parse(SECOND).unwrap()];
    catalog
        .roll_back(&Rollback {
            environment: "prod",
            current: second.manifest_id(),
            target: first.manifest_id(),
            withdrawn: &withdrawn,
            reason: "bad data",
            at: parse_rfc3339("2026-11-22T13:00:00Z").unwrap(),
            clock: &clock,
        })
        .unwrap();
    files
}

/// Runs `mergus <args>` in the project of `files`.
fn mergus(files: &SimFileSystem, args: &[&str]) -> Outcome {
    Setup {
        files,
        cwd: ROOT,
        args,
        vars: &[],
        random: &SimRandom::new(1),
        seed: 1,
        terminal: false,
        input: None,
    }
    .run()
}

/// The document `mergus audit gold.sales.orders --at <at> --json` prints.
fn audited(files: &SimFileSystem, at: &str) -> Value {
    let outcome = mergus(files, &["audit", "gold.sales.orders", "--at", at, "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert_eq!(outcome.stdout.lines().count(), 1, "{outcome:?}");
    serde_json::from_str(outcome.stdout.trim_end()).unwrap()
}

/// The document of the manifest `id`, withdrawn later or not, at `version`.
fn expected(id: &str, published_at: &str, withdrawn: bool, version: &str) -> Value {
    json!({
        "contract": "mergus_audit_at", "contract_version": 1, "environment": "prod",
        "table": "gold.sales.orders", "manifest_id": id, "published_at": published_at,
        "withdrawn": withdrawn,
        "entry": {
            "physical": format!("orders__{version}"), "data_version": version,
            "freshness": {"fresh": "1h"},
            "quality": {"status": "passed", "passed": 1, "warned": 0, "failed": 0},
            "health": {"status": "healthy"},
        },
        "retained": false, "quality": [], "loads": [],
    })
}

/// The code of the one diagnostic of `outcome`, which ends with exit code 1.
fn refused(outcome: &Outcome) -> String {
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    let diagnostics = outcome.of("diagnostic");
    assert_eq!(diagnostics.len(), 1, "{outcome:?}");
    diagnostics[0]["code"].as_str().unwrap().to_owned()
}

#[test]
fn mg_req_1123_audit_at_time() {
    let files = files();
    let first = |withdrawn| expected(FIRST, "2026-11-22T10:00:00.000Z", withdrawn, "1");
    assert_eq!(audited(&files, "2026-11-22T10:00:00Z"), first(false));
    assert_eq!(audited(&files, "2026-11-22T11:59:59.999Z"), first(false));
    let second = expected(SECOND, "2026-11-22T12:00:00.000Z", true, "2");
    assert_eq!(audited(&files, "2026-11-22T13:30:00+01:00"), second);
    assert_eq!(audited(&files, "2026-11-22T13:00:00Z"), first(false));
    assert_eq!(audited(&files, "2026-11-23T00:00:00-05:00"), first(false));
    let human = mergus(
        &files,
        &["audit", "gold.sales.orders", "--at", "2026-11-22T12:30:00Z"],
    );
    assert_eq!(human.exit, 0, "{human:?}");
    assert_eq!(
        human.stdout,
        format!(
            "manifest {SECOND}  published 2026-11-22T12:00:00.000Z  withdrawn later\n\
             table gold.sales.orders  physical orders__2  data_version 2\n\
             freshness  fresh 1h\n\
             quality  failed 0  passed 1  status passed  warned 0\n\
             health  status healthy\n\
             tests: not retained\n\
             loads: not retained\n"
        )
    );
}

#[test]
fn mg_req_1123_audit_at_time_before_the_first_move_or_without_the_table_stops() {
    let files = files();
    let before = [
        "audit",
        "gold.sales.orders",
        "--at",
        "2026-11-22T09:59:59Z",
        "--json",
    ];
    assert_eq!(refused(&mergus(&files, &before)), "MG-1103");
    let unknown = [
        "audit",
        "gold.sales.shops",
        "--at",
        "2026-11-22T11:00:00Z",
        "--json",
    ];
    assert_eq!(refused(&mergus(&files, &unknown)), "MG-1103");
    // MG-REQ-0359: a name close to that of a table says which.
    for (name, hint) in [
        ("gold.sales.ordres", Some("Use `gold.sales.orders`.")),
        ("gold.finance.invoices", None),
    ] {
        let outcome = mergus(
            &files,
            &["audit", name, "--at", "2026-11-22T11:00:00Z", "--json"],
        );
        assert_eq!(refused(&outcome), "MG-1103");
        let found = outcome.of("diagnostic")[0]["hint"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(found.starts_with("Use `"), hint.is_some(), "{found}");
        assert!(hint.is_none_or(|hint| hint == found), "{found}");
    }
    // With `--at`, `verify` is a table name (MG-REQ-1123.1).
    let verify = ["audit", "verify", "--at", "2026-11-22T11:00:00Z", "--json"];
    assert_eq!(refused(&mergus(&files, &verify)), "MG-1103");
    let chains = mergus(&files, &["audit", "verify"]);
    assert_eq!(chains.exit, 0, "{chains:?}");
}

#[test]
fn mg_req_1123_audit_at_needs_a_time_with_an_offset() {
    let files = files();
    for at in [
        "2026-11-22T11:00:00",
        "2026-11-22 11:00:00Z",
        "yesterday",
        "2026-11-22T11:00:00+1:00",
    ] {
        let args = ["audit", "gold.sales.orders", "--at", at, "--json"];
        assert_eq!(refused(&mergus(&files, &args)), "MG-1301", "{at}");
    }
    let missing = ["audit", "gold.sales.orders", "--json"];
    assert_eq!(refused(&mergus(&files, &missing)), "MG-1301");
}

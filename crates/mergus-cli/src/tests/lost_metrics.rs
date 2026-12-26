//! MG-REQ-0751.4: a project that lost the semantic model `prod` was published with stops before
//! it executes anything, and publishes without metrics only when the run forces it.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_ports::real::RealDatabase;
use mergus_sim::SimFileSystem;

use super::ROOT;
use super::publish::{MODEL_HASH, lake, published, publishing, run_on};

/// Runs and promotes the project of `files`, which lost its semantic model: each is refused, says
/// both ways out and executes nothing.
fn refused(files: &SimFileSystem, database: &RealDatabase) {
    for args in [
        &["run", "--json"][..],
        &["promote", "staging", "--to", "prod", "--yes", "--json"],
    ] {
        if args[0] == "promote" {
            let toml = Path::new(ROOT).join("project.toml");
            let mut text = files.read(&toml).unwrap();
            text.extend(b"[environments.staging]\n");
            files.write(&toml, &text).unwrap();
        }
        let outcome = run_on(files, database, 8, args);
        assert_eq!(outcome.exit, 1, "{args:?}: {outcome:?}");
        let diagnostics = outcome.of("diagnostic");
        assert_eq!(diagnostics.len(), 1, "{outcome:?}");
        assert_eq!(diagnostics[0]["code"], "MG-0721", "{outcome:?}");
        let hint = diagnostics[0]["hint"].as_str().unwrap();
        for way in ["ossie/latest", "--force-schema --reason <text>"] {
            assert!(hint.contains(way), "{hint}");
        }
        assert!(outcome.of("step_started").is_empty(), "{outcome:?}");
    }
}

#[test]
fn mg_req_0751_4_a_lost_semantic_model_stops_the_run() {
    let Some((gold, database)) = lake("lost-metrics") else {
        return;
    };
    let files = publishing(&gold);
    let outcome = run_on(&files, &database, 7, &["run", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let first = published(&files, &gold).unwrap();
    assert_eq!(first.model_hash.as_deref(), Some(MODEL_HASH));
    assert_eq!(first.contract_version, 1);

    let ossie = Path::new(ROOT).join("ossie");
    files.remove_dir_all(&ossie).unwrap();
    refused(&files, &database);
    let kept = published(&files, &gold).unwrap();
    assert_eq!(kept.manifest_id, first.manifest_id);

    let forced = ["run", "--force-schema", "--reason", "no metrics", "--json"];
    let outcome = run_on(&files, &database, 9, &forced);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let told = outcome.of("diagnostic");
    let codes: Vec<_> = told.iter().map(|one| one["code"].clone()).collect();
    assert_eq!(codes, ["MG-0721", "MG-0214"], "{outcome:?}");
    assert!(told.iter().all(|one| one["severity"] == "warning"));
    let reason = told[1]["message"].as_str().unwrap();
    assert!(reason.contains("no metrics"), "{reason}");
    let second = published(&files, &gold).unwrap();
    assert_eq!((second.contract_version, second.model_hash), (2, None));
    assert_eq!(second.previous_manifest_id, Some(first.manifest_id));

    // The next run has nothing left to lose.
    let outcome = run_on(&files, &database, 10, &["run", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    assert!(outcome.of("diagnostic").is_empty(), "{outcome:?}");
}

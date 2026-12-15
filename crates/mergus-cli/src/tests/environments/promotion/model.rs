//! MG-REQ-1224 and MG-REQ-1225: a new Ossie model reaches `prod` with the data it was validated
//! with, and only a commit of the promotion branch is promoted.

use super::super::super::publish::{MODEL_HASH, lake};
use std::path::Path;

use mergus_ports::FileSystem;

use super::super::super::ROOT;
use super::super::{forget_candidates, manifest_of, only_diagnostic, write};
use super::{FIRST, Git, SECOND, change_big_orders, ran_git, run_git, shared};

/// The `model_hash` Menura gives the new Ossie model.
const NEW_MODEL_HASH: &str = "4e07408562bedb8b60ce05c1decfe3ad16b72230967de01f640b7e4729b49fce";

#[test]
fn mg_req_1224_model_and_data_promoted_together() {
    let Some((gold, database)) = lake("model") else {
        return;
    };
    let files = shared(&gold);
    let mut git = Git::on_main();
    git.hashes.push(("sales_v2.yaml", NEW_MODEL_HASH));
    ran_git(&files, &database, &git, 7, &["run", "--json"]);
    let prod = manifest_of(&files, &gold, "prod").unwrap();
    assert_eq!(prod.model_hash, MODEL_HASH);
    forget_candidates(&files);

    // The change brings a new Ossie model: `staging` validates its catalog against it.
    write(&files, "ossie/sales_v2.yaml", "model: sales\n");
    write(&files, "ossie/latest", "sales_v2.yaml\n");
    change_big_orders(&files, 2);
    ran_git(
        &files,
        &database,
        &git,
        8,
        &["run", "--env", "staging", "--json"],
    );
    let staging = manifest_of(&files, &gold, "staging").unwrap();
    assert_eq!(staging.model_hash, NEW_MODEL_HASH);
    let commands = git.menura_commands();
    let checked = |model: &str| {
        commands
            .iter()
            .any(|command| command.starts_with("integrity-checks") && command.contains(model))
    };
    assert!(checked("sales_v2.yaml"), "{commands:?}");

    // One pointer move takes the model and the data to `prod`; nothing is validated again.
    ran_git(
        &files,
        &database,
        &git,
        9,
        &["promote", "staging", "--to", "prod", "--json"],
    );
    assert_eq!(git.menura_commands(), commands);
    let promoted = manifest_of(&files, &gold, "prod").unwrap();
    assert_eq!(promoted.model_hash, NEW_MODEL_HASH);
    assert_eq!(promoted.schema_document_id, staging.schema_document_id);
    assert_eq!(promoted.state_document_id, staging.state_document_id);
    assert_eq!(promoted.tables, staging.tables);
}

#[test]
fn mg_req_1225_promote_requires_main_commit() {
    let Some((gold, database)) = lake("branch") else {
        return;
    };
    let files = shared(&gold);
    let git = Git::on_main();
    ran_git(&files, &database, &git, 7, &["run", "--json"]);
    let prod = manifest_of(&files, &gold, "prod").unwrap();
    forget_candidates(&files);

    // `staging` is built from `SECOND`, which is not on `main` yet.
    git.set(|repository| repository.head = Some(SECOND));
    change_big_orders(&files, 2);
    ran_git(
        &files,
        &database,
        &git,
        8,
        &["run", "--env", "staging", "--json"],
    );
    let promote = ["promote", "staging", "--to", "prod", "--json"];
    let refused = run_git(&files, &database, &git, 9, &promote);
    let message = only_diagnostic(&refused, "MG-1209");
    assert!(
        message.contains(SECOND) && message.contains("`main`"),
        "{message}"
    );
    assert_eq!(refused.exit, 1, "{refused:?}");
    assert_eq!(manifest_of(&files, &gold, "prod").unwrap(), prod);

    // No `git`, or outside a work tree: refused the same way.
    git.set(|repository| repository.head = None);
    let outside = run_git(&files, &database, &git, 10, &promote);
    only_diagnostic(&outside, "MG-1209");

    // Once `SECOND` is merged into `main`, it is promoted.
    git.set(|repository| {
        repository.head = Some(SECOND);
        repository.main = vec![FIRST, SECOND];
    });
    ran_git(&files, &database, &git, 11, &promote);
    let promoted = manifest_of(&files, &gold, "prod").unwrap();
    assert_eq!(promoted.source_commit.as_deref(), Some(SECOND));

    // A manifest without `source_commit`, built from a work tree with a change, is refused.
    git.set(|repository| repository.dirty = true);
    forget_candidates(&files);
    change_big_orders(&files, 0);
    ran_git(
        &files,
        &database,
        &git,
        12,
        &["run", "--env", "staging", "--json"],
    );
    let dirty = run_git(&files, &database, &git, 13, &promote);
    let message = only_diagnostic(&dirty, "MG-1209");
    assert!(message.contains("`none`"), "{message}");

    // MG-REQ-1225.2: when `prod` moved, the working tree is checked before the run starts.
    git.set(|repository| repository.dirty = false);
    forget_candidates(&files);
    change_big_orders(&files, 1);
    ran_git(&files, &database, &git, 14, &["run", "--json"]);
    git.set(|repository| repository.dirty = true);
    let staging = manifest_of(&files, &gold, "staging").unwrap();
    let replan = run_git(&files, &database, &git, 15, &promote);
    only_diagnostic(&replan, "MG-1209");
    assert!(replan.of("step_started").is_empty(), "{replan:?}");
    assert_eq!(manifest_of(&files, &gold, "staging").unwrap(), staging);

    // `[promotion]` names the branch; a commit reachable from `origin` counts.
    let path = Path::new(ROOT).join("project.toml");
    let mut toml = String::from_utf8(files.read(&path).unwrap()).unwrap();
    toml.push_str("[promotion]\nbranch = \"release\"\n");
    files.write(&path, toml.as_bytes()).unwrap();
    git.set(|repository| repository.dirty = false);
    forget_candidates(&files);
    change_big_orders(&files, 2);
    ran_git(
        &files,
        &database,
        &git,
        16,
        &["run", "--env", "staging", "--json"],
    );
    let on_main = run_git(&files, &database, &git, 17, &promote);
    let message = only_diagnostic(&on_main, "MG-1209");
    assert!(message.contains("`release`"), "{message}");
    git.set(|repository| repository.origin_release = vec![SECOND]);
    ran_git(&files, &database, &git, 18, &promote);
}

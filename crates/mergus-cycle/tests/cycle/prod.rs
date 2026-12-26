//! An instant promotion (MG-REQ-1222, MG-REQ-1223), on the project of `mergus diff`.

#![cfg(test)]

use std::path::Path;

use mergus_catalog::CatalogStore;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_cycle::{
    Git, PromoteError, PromotePorts, PromoteProject, Promotion, check_commit, named_elsewhere,
    promote, read_source, source_commit,
};
use mergus_ports::real::{RealClock, RealFileSystem, RealRandom};
use mergus_ports::{PortError, Process, ProcessCommand, ProcessOutput};
use mergus_project::{PROD, read_configuration};
use mergus_publish::{Previous, gold_lake, prod_gold};
use mergus_sim::SimEnvironment;

use crate::diff::{PROD_MANIFEST, project, publish_both};

/// The current manifest of `prod` in the gold of the project at `root`.
fn prod_manifest(root: &Path) -> MergusManifest {
    let catalog = CatalogStore::local(&RealFileSystem, &root.join("gold"));
    let current = Previous::read(&catalog, PROD).unwrap().unwrap();
    current.manifest().clone()
}

#[test]
fn mg_req_1222_an_environment_of_the_prod_store_is_promoted_into_it() {
    let root = project();
    let configuration = read_configuration(&RealFileSystem, &root).unwrap();
    let project = PromoteProject {
        root: &root,
        configuration: &configuration,
    };
    let source = |environment| read_source(&RealFileSystem, project, environment);
    let never = source("staging").unwrap_err();
    assert!(matches!(never, PromoteError::NeverPublished { .. }));

    // The place gold has today: one that moved needs a DuckDB (MG-REQ-0530.3).
    let lake = gold_lake(&root, &prod_gold(&configuration).unwrap()).unwrap();
    let here = format!("ducklake:{}", lake.metadata);
    publish_both(&root, &here, "1");
    let staging = source("staging").unwrap();
    assert_eq!(staging.prod_id(), Some(PROD_MANIFEST));
    assert!(staging.instant());
    let clock = RealClock::new();
    let ports = PromotePorts {
        files: &RealFileSystem,
        clock: &clock,
        random: &RealRandom::new(),
        database: None,
    };
    let promotion = Promotion {
        run_id: "2cf7651916cd43dd8448eb211c80319c",
        mergus_version: "0.8.0",
    };
    let promoted = promote(ports, project, &staging, promotion).unwrap();
    assert_eq!(promoted.tables, 3);
    let prod = prod_manifest(&root);
    assert_eq!(prod.manifest_id, promoted.manifest_id);
    assert_eq!(prod.previous_manifest_id.as_deref(), Some(PROD_MANIFEST));
    assert_eq!(prod.base_manifest_id, None);
    assert_eq!(prod.run_id, promotion.run_id);

    // `prod` moved, so the same source is no longer promoted instantly.
    let moved = promote(ports, project, &source("staging").unwrap(), promotion);
    assert!(matches!(moved, Err(PromoteError::ProdMoved { .. })));
}

/// MG-REQ-0530.5: a manifest of before the store moved names the place it had, and one of today
/// names none.
#[test]
fn mg_req_0530_5_a_manifest_that_names_another_place_is_found() {
    for moved in [false, true] {
        let root = project();
        let configuration = read_configuration(&RealFileSystem, &root).unwrap();
        let lake = gold_lake(&root, &prod_gold(&configuration).unwrap()).unwrap();
        let here = format!("ducklake:{}", lake.metadata);
        let named = if moved { "ducklake:/old/gold" } else { &here };
        publish_both(&root, named, "1");
        let both = [&configuration, &configuration];
        let found = named_elsewhere(&RealFileSystem, &root, both, PROD_MANIFEST);
        assert_eq!(found.as_deref(), moved.then_some(named));
        let unknown = "11f067aa0ba902b7a3ce929d0e0e4737";
        assert_eq!(named_elsewhere(&RealFileSystem, &root, both, unknown), None);
    }
}

/// A `git` whose work tree has `changes` and whose `HEAD` is `head`.
struct Tree {
    changes: &'static str,
    head: (i32, &'static str),
    /// The reference its commits are on.
    branch: &'static str,
}

impl Process for Tree {
    fn run(&self, command: &ProcessCommand) -> Result<ProcessOutput, PortError> {
        // MG-REQ-1067: it gets the configuration of the person, and no secret.
        assert!(command.clear_env);
        assert_eq!(command.env, [("HOME".to_owned(), "/home/ana".to_owned())]);
        let (code, stdout) = match command.args[0].as_str() {
            "status" => (0, self.changes),
            "merge-base" => (i32::from(command.args[3] != self.branch), ""),
            _ => self.head,
        };
        Ok(ProcessOutput {
            code: Some(code),
            stdout: stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
        })
    }
}

/// MG-REQ-1209.3: the commit of a run is `HEAD`, of a clean work tree only.
#[test]
fn mg_req_1209_3_the_commit_is_the_head_of_a_clean_tree() {
    let vars = [("HOME", "/home/ana"), ("PGPASSWORD", "x")];
    let environment = SimEnvironment::new(vars, None);
    let commit = |changes, head| {
        let git = Git {
            process: &Tree {
                changes,
                head,
                branch: "",
            },
            environment: &environment,
        };
        source_commit(git, Path::new("/shop"))
    };
    assert_eq!(commit("\n", (0, "1a2b\n")).as_deref(), Some("1a2b"));
    for (changes, head) in [
        (" M a.sql\n", (0, "1a2b\n")),
        ("", (128, "HEAD\n")),
        ("", (0, "\n")),
    ] {
        assert_eq!(commit(changes, head), None);
    }
}

/// MG-REQ-1225.1: a commit is promoted from the branch, here or at `origin`, and no other.
#[test]
fn mg_req_1225_1_a_commit_is_on_the_promotion_branch() {
    let environment = SimEnvironment::new([("HOME", "/home/ana")], None);
    let checked = |branch, commit| {
        let git = Git {
            process: &Tree {
                changes: "",
                head: (0, "1a2b"),
                branch,
            },
            environment: &environment,
        };
        check_commit(git, Path::new("/shop"), commit, "main").is_ok()
    };
    for branch in ["refs/heads/main", "refs/remotes/origin/main"] {
        assert!(checked(branch, Some("1a2b")), "{branch}");
        assert!(!checked(branch, Some("--all")), "{branch}");
        assert!(!checked(branch, None), "{branch}");
    }
    assert!(!checked("refs/heads/other", Some("1a2b")));
}

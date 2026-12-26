//! Tests of the `release-trigger` check on workflows written inline (MG-REQ-1715).

use super::{check, judge};
use crate::workspace;
use mergus_repo::yaml::{self, Node};

/// The workflow that builds the files of a release, which others call.
const RELEASE_BUILD: &str = "./.github/workflows/release-build.yml";

/// The text of the workflow `name` of this repository.
fn workflow(name: &str) -> String {
    let path = workspace::root().unwrap().join(".github/workflows");
    workspace::read(&path.join(name)).unwrap()
}

/// The jobs of a workflow, by name.
fn jobs(workflow: &str) -> Vec<(String, Node)> {
    let Node::Map(root) = yaml::parse(workflow).unwrap() else {
        panic!("the workflow is not a mapping");
    };
    match root.into_iter().find(|(key, _)| key == "jobs") {
        Some((_, Node::Map(jobs))) => jobs,
        _ => panic!("the workflow has no jobs"),
    }
}

/// The names of the jobs that `job` waits for.
fn needs(job: &Node) -> Vec<&str> {
    match job.get("needs") {
        Some(Node::List(names)) => names.iter().filter_map(Node::as_str).collect(),
        Some(name) => name.as_str().into_iter().collect(),
        None => Vec::new(),
    }
}

/// A finding of a workflow that grants `grants` without being a release workflow.
fn finding(grants: &str) -> Result<Option<String>, String> {
    Ok(Some(format!(
        "MG-REQ-1715: grants {grants} and is triggered by something other than a push of \
         tags matching `v*`"
    )))
}

#[test]
fn mg_req_1715_a_release_workflow_may_write() {
    for workflow in [
        "on:\n  push:\n    tags: ['v*']\npermissions:\n  contents: write\n",
        "on:\n  push:\n    tags:\n      - \"v*\"  # releases\n      - '!v0.0.*'\n\
         jobs:\n  publish:\n    permissions: { id-token: write, packages: write }\n    \
         steps:\n      - run: |\n          echo on: push\n",
        "\"on\": { push: { tags: [v*.*.*] } }\npermissions: write-all\n",
    ] {
        assert_eq!(judge(workflow), Ok(None), "{workflow}");
    }
}

#[test]
fn mg_req_1715_a_workflow_that_only_reads_passes() {
    for workflow in [
        "on: [pull_request, push]\npermissions:\n  contents: read\n  actions: write\n",
        "on: pull_request\npermissions: read-all\njobs:\n  a:\n    permissions:\n      \
         contents: read\n    steps:\n      - run: |\n          contents: write\n",
        "on: push\njobs:\n  a:\n    runs-on: ubuntu-latest\n",
    ] {
        assert_eq!(judge(workflow), Ok(None), "{workflow}");
    }
}

#[test]
fn mg_req_1715_a_writing_workflow_with_another_trigger_fails() {
    let cases = [
        (
            "on: push\npermissions:\n  contents: write\n",
            "`contents: write`",
        ),
        (
            "on:\n  push:\n    tags: [v*]\n  workflow_dispatch:\npermissions:\n  \
             packages: write\n",
            "`packages: write`",
        ),
        (
            "on:\n  push:\n    branches: [main]\n    tags: [v*]\njobs:\n  a:\n    \
             permissions:\n      id-token: write\n",
            "`id-token: write`",
        ),
        (
            "on:\n  push:\n    tags: ['*']\npermissions: write-all\n",
            "`contents: write`, `packages: write`, `id-token: write`",
        ),
        (
            "on:\n  push:\n    tags-ignore: [x]\npermissions: {contents: write}\n",
            "`contents: write`",
        ),
        (
            "on:\n  workflow_call:\npermissions:\n  contents: write\n",
            "`contents: write`",
        ),
        (
            "on:\n  pull_request_target:\njobs:\n  a:\n    permissions:\n      \
             contents: write # needed\n",
            "`contents: write`",
        ),
    ];
    for (workflow, grants) in cases {
        assert_eq!(judge(workflow), finding(grants), "{workflow}");
    }
}

#[test]
fn mg_req_1715_a_workflow_that_does_not_parse_fails() {
    assert!(judge("on:\n  push:\n      tags: [v*]\n    bad: x\n").is_err());
    assert!(judge("on: [push\n").is_err());
}

#[test]
fn mg_req_1715_the_workflows_of_this_repository_pass() {
    assert!(check(&workspace::root().unwrap()).is_ok());
}

#[test]
fn mg_req_1607_the_release_and_the_campaign_build_the_files_with_one_workflow() {
    for (name, last) in [
        ("release.yml", "release-artifacts"),
        ("simulation-campaign.yml", "summary"),
    ] {
        let jobs = jobs(&workflow(name));
        let calls = |job: &Node| job.get("uses").and_then(Node::as_str) == Some(RELEASE_BUILD);
        let (called, _) = jobs.iter().find(|(_, job)| calls(job)).unwrap();
        let (_, last) = jobs.iter().find(|(job, _)| job == last).unwrap();
        assert!(needs(last).contains(&called.as_str()), "{name}");
    }
}

#[test]
fn mg_req_1607_the_files_pass_between_systems_and_attempts() {
    for name in ["release.yml", "release-build.yml"] {
        let text = workflow(name);
        // A cache saved on Windows is never found on Linux.
        assert!(!text.contains("actions/cache"), "{name}");
        assert!(!text.contains("github.run_attempt"), "{name}");
        assert!(text.contains("gh run download"), "{name}");
    }
}

#[test]
fn mg_req_1607_the_workflow_that_builds_the_files_neither_signs_nor_attaches() {
    let text = workflow("release-build.yml");
    for write in [": write", "attest-blob", "gh release upload"] {
        assert!(!text.contains(write), "{write}");
    }
}

#[test]
fn mg_req_1607_each_file_has_a_statement_v1_that_is_signed_as_it_is() {
    let build = workflow("release-build.yml");
    assert!(build.contains("_type: \"https://in-toto.io/Statement/v1\""));
    let release = workflow("release.yml");
    assert!(release.contains("--statement \"$RUNNER_TEMP/tools/statements/$file.json\""));
    // With a predicate alone, cosign writes a statement v0.1.
    assert!(!release.contains("--predicate"));
}

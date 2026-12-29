//! MG-REQ-1008: the secret references of the files of a project, in the order of its files.

use std::path::Path;

use mergus_sim::SimFileSystem;
use mergus_upkeep::references;

use crate::support::{ROOT, project};

#[test]
fn mg_req_1008_the_references_of_a_project_are_listed() {
    let files = project(&[
        (
            "code/project.toml",
            "name = \"shop\"\n[alerts]\nwebhook = { secret = \"hook\" }\n",
        ),
        (
            "code/sources/crm.toml",
            "# connection = { secret = \"old\" }\nkind = \"database\"\nengine = \"postgresql\"\n\
             connection = { file = \"keys/crm\" }\n[tables.orders]\n",
        ),
        (
            "code/sources/notes.md",
            "connection = { secret = \"notes\" }\n",
        ),
        (
            "code/sources/till.toml",
            "kind = \"database\"\nconnection = { secret = \"till\" }\n",
        ),
    ]);
    let found = references(&files, Path::new(ROOT)).unwrap();
    let found: Vec<String> = found
        .iter()
        .map(|used| {
            format!(
                "{}:{} {} {}",
                used.path,
                used.line,
                used.key,
                used.form.text()
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            "code/project.toml:3 alerts.webhook { secret = \"hook\" }",
            "code/sources/crm.toml:4 connection { file = \"keys/crm\" }",
            "code/sources/till.toml:2 connection { secret = \"till\" }",
        ]
    );
    let error = references(&SimFileSystem::new(), Path::new(ROOT)).unwrap_err();
    assert_eq!(error.code(), "MG-1303");
}

//! The command as the release workflow calls it (MG-REQ-1629).

use serde_json::Value;

use super::{COMMIT, release_files};
use crate::release_sheet::{PROJECT_SCHEMA, run};
use crate::workspace;

#[test]
fn mg_req_1629_the_command_writes_the_sheet_beside_the_files() {
    let directory = release_files("sheet-command");
    let schema = workspace::root().unwrap().join(PROJECT_SCHEMA);
    let args = [
        "--directory",
        directory.to_str().unwrap(),
        "--version",
        "0.9.0",
        "--commit",
        COMMIT,
        "--previous-schema",
        schema.to_str().unwrap(),
    ];
    run(&args.map(str::to_owned)).unwrap();
    let text = workspace::read(&directory.join("mergus-0.9.0-release.json")).unwrap();
    let sheet: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(sheet["source"]["commit"], COMMIT);
    assert!(run(&[]).is_err());
}

//! MG-REQ-1002: no value of the command line that looks like a secret is in what the real binary
//! prints, nor in a file it writes: the project, its journal, its report and its catalogs.

#![cfg(test)]

use std::path::{Path, PathBuf};

use mergus_ports::real::{RealFileSystem, RealProcess};
use mergus_ports::{FileSystem, Process, ProcessCommand};

use crate::support::{has_extensions, new_project, write};

/// The password of the values given.
const PASSWORD: &str = "hunter2";

/// Every file under `root` that holds `text`.
fn holding(root: &Path, text: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut left = vec![root.to_path_buf()];
    for _ in 0..10_000 {
        let Some(path) = left.pop() else {
            return found;
        };
        if let Ok(entries) = RealFileSystem.list_dir(&path) {
            left.extend(entries);
            continue;
        }
        let bytes = RealFileSystem.read(&path).unwrap_or_default();
        if bytes
            .windows(text.len())
            .any(|part| part == text.as_bytes())
        {
            found.push(path);
        }
    }
    panic!("more than 10000 files: {left:?}");
}

/// What the command `args` printed in `root`, and its exit code.
fn printed(root: &Path, args: &[&str]) -> (String, Option<i32>) {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env: Vec::new(),
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let shown = [output.stdout, output.stderr].concat();
    (String::from_utf8_lossy(&shown).into_owned(), output.code)
}

#[test]
fn mg_req_1002_no_file_holds_a_secret_of_the_command_line() {
    if !has_extensions() {
        return;
    }
    let root = new_project("secret-arguments");
    write(&root.join("code/models").join("kept.sql"), "SELECT 1 AS id");
    let declared = String::from_utf8(
        RealFileSystem
            .read(&root.join("code/project.toml"))
            .unwrap(),
    );
    let declared = format!("{}\n[parameters]\ncountry = \"PE\"\n", declared.unwrap());
    write(&root.join("code/project.toml"), &declared);

    let url = format!("postgres://u:{PASSWORD}@h/db");
    let param = format!("country=\"{url}\"");
    // The second call of the key has other arguments: `--json`.
    let commands: [(&[&str], [i32; 2]); 5] = [
        (&["run", "--force-schema", "--reason", &url], [0, 0]),
        (&["run", "--idempotency-key", &url], [0, 1]),
        (&["run", &url], [1, 1]),
        (&["run", "--exclude", &url], [1, 1]),
        (&["preview", "kept", "--param", &param], [1, 1]),
    ];
    for (command, expected) in commands {
        for (more, expected) in [[].as_slice(), &["--json"]].into_iter().zip(expected) {
            let args = [command, more].concat();
            let (shown, code) = printed(&root, &args);
            assert_eq!(code, Some(expected), "{args:?}: {shown}");
            assert!(!shown.contains(PASSWORD), "{args:?}: {shown}");
        }
    }
    let project = root.parent().unwrap();
    assert_eq!(holding(project, PASSWORD), Vec::<PathBuf>::new());
    // The files searched are those of the runs: their reports and their log.
    assert!(!holding(project, "run_id").is_empty());
}

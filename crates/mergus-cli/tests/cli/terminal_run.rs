//! A person at a real terminal, with the real binary: Ctrl-C ends a command through its own end
//! (MG-REQ-0710.4), and `mergus init` asks and reads the answers (MG-REQ-1349.1). On Linux, the
//! coreutils `timeout` sends the signal and `script`, of util-linux, gives the terminal.

use std::path::Path;

use mergus_ports::real::{RealFileSystem, RealProcess};
use mergus_ports::{FileSystem, Process, ProcessCommand, ProcessOutput};

use crate::support::{new_project, write};

const MERGUS: &str = env!("CARGO_BIN_EXE_mergus");

/// Runs `program` with `args` in `directory`.
#[cfg(test)]
fn ran(program: &str, args: &[&str], directory: &Path) -> ProcessOutput {
    let command = ProcessCommand {
        program: program.to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(directory.to_path_buf()),
        env: Vec::new(),
        clear_env: false,
    };
    RealProcess.run(&command).unwrap()
}

#[test]
fn mg_req_0710_4_an_interrupted_command_still_says_its_end() {
    let root = new_project("interrupt");
    write(&root.join("models").join("one.sql"), "SELECT 1 AS id");
    // The signal goes to the binary alone, and a binary that does not answer it is killed.
    let words = "--foreground --preserve-status --signal INT --kill-after 60 3";
    let words = words.split(' ').chain([MERGUS, "dev", "--json"]);
    let output = ran("timeout", &words.collect::<Vec<_>>(), &root);
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.code, Some(0), "{text}");
    let last: serde_json::Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    assert_eq!(last["type"], "run_finished", "{text}");
    assert_eq!(last["status"], "succeeded", "{text}");
}

#[test]
fn mg_req_1349_1_a_person_at_a_terminal_is_asked() {
    // Beside the project: `init` makes one of the directory it runs in.
    let empty = new_project("asked").with_file_name("empty");
    write(&empty.join("notes.txt"), "none");
    let init = format!("script -qec '{MERGUS} init' /dev/null");
    let asked = format!("printf 'shop\\n\\nmy_gold\\n' | {init}");
    let output = ran("sh", &["-c", &asked], &empty);
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.code, Some(0), "{text}");
    assert!(text.contains("Gold location ["), "{text}");
    let project = RealFileSystem.read(&empty.join("project.toml")).unwrap();
    let project = String::from_utf8(project).unwrap();
    assert!(project.contains("name = \"shop\""), "{project}");
    assert!(project.contains("location = \"my_gold\""), "{project}");
}

/// Lines that no person types answer no question: every default is taken.
#[test]
fn mg_req_1349_1_without_a_terminal_nothing_is_asked() {
    let empty = new_project("unasked").with_file_name("empty");
    write(&empty.join("notes.txt"), "none");
    let init = format!("printf 'shop\\n\\nmy_gold\\n' | '{MERGUS}' init 2>&1");
    let output = ran("sh", &["-c", &init], &empty);
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.code, Some(0), "{text}");
    assert!(!text.contains("Project name"), "{text}");
    let project = RealFileSystem.read(&empty.join("project.toml")).unwrap();
    let project = String::from_utf8(project).unwrap();
    assert!(project.contains("name = \"empty\""), "{project}");
}

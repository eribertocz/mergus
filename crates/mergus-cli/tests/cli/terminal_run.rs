//! A person at a real terminal, with the real binary: Ctrl-C ends a command through its own end
//! (MG-REQ-0710.4), and `mergus init` asks and reads the answers (MG-REQ-1349.1). On Linux, the
//! coreutils `timeout` sends the signal and `script`, of util-linux, gives the terminal.

use std::path::Path;

use mergus_ports::real::{RealFileSystem, RealProcess};
use mergus_ports::{FileSystem, Process, ProcessCommand, ProcessOutput};

use crate::support::{declare, new_project, write};
use mergus_sim::WrittenModel;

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
    let one = WrittenModel::sql("intermediate.one", &[], &["id: int32"], "SELECT 1 AS id");
    declare(&root, &[one]);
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
    let asked = format!("printf 'shop\\n\\nmy_data\\n' | {init}");
    let output = ran("sh", &["-c", &asked], &empty);
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.code, Some(0), "{text}");
    assert!(text.contains("Place of the data files ["), "{text}");
    let project = RealFileSystem
        .read(&empty.join("code/project.toml"))
        .unwrap();
    let project = String::from_utf8(project).unwrap();
    assert!(project.contains("name = \"shop\""), "{project}");
    assert!(project.contains("data = \"my_data\""), "{project}");
}

/// Lines that no person types answer no question: every default is taken.
#[test]
fn mg_req_1349_1_without_a_terminal_nothing_is_asked() {
    let empty = new_project("unasked").with_file_name("empty");
    write(&empty.join("notes.txt"), "none");
    let init = format!("printf 'shop\\n\\nmy_data\\n' | '{MERGUS}' init 2>&1");
    let output = ran("sh", &["-c", &init], &empty);
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.code, Some(0), "{text}");
    assert!(!text.contains("Project name"), "{text}");
    let project = RealFileSystem
        .read(&empty.join("code/project.toml"))
        .unwrap();
    let project = String::from_utf8(project).unwrap();
    assert!(project.contains("name = \"empty\""), "{project}");
}

/// A secret typed at a terminal is asked for once and is not shown; one that a program writes is
/// read without a question. `--dry-run` leaves the keychain of this machine alone.
#[test]
fn mg_req_1007_2_a_secret_is_typed_without_being_shown() {
    let root = new_project("secret-typed");
    let secret = format!("{MERGUS} secret set crm --dry-run");
    // The answer comes once the question is there and the terminal shows no more what is typed.
    let typed = "for wait in $(seq 100); do grep -q Value shown && break; sleep 0.1; done; sleep 1; \
         printf 'hunter2\\n'";
    let asked = format!(": > shown; ({typed}) | script -qec '{secret}' /dev/null > shown");
    let output = ran("sh", &["-c", &asked], &root);
    let shown = RealFileSystem.read(&root.join("shown")).unwrap();
    let shown = String::from_utf8(shown).unwrap();
    assert_eq!(output.code, Some(0), "{shown}");
    assert_eq!(shown.matches("Value of secret crm: ").count(), 1, "{shown}");
    assert!(!shown.contains("hunter2"), "{shown}");

    let piped = format!("printf 'hunter2\\n' | {secret} 2>&1");
    let output = ran("sh", &["-c", &piped], &root);
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.code, Some(0), "{text}");
    assert!(!text.contains("Value of secret"), "{text}");
}

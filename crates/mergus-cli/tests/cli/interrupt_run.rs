//! MG-REQ-0710.4: Ctrl-C ends a command through its own end, with the real binary: `mergus dev`
//! says that it finished. The coreutils `timeout` sends the signal, on Linux.

use mergus_ports::real::RealProcess;
use mergus_ports::{Process, ProcessCommand};

use crate::support::{new_project, write};

#[test]
fn mg_req_0710_4_an_interrupted_command_still_says_its_end() {
    let root = new_project("interrupt");
    write(&root.join("models").join("one.sql"), "SELECT 1 AS id");
    // The signal goes to the binary alone, and a binary that does not answer it is killed.
    let words = "--foreground --preserve-status --signal INT --kill-after 60 3";
    let dev = [env!("CARGO_BIN_EXE_mergus"), "dev", "--json"];
    let command = ProcessCommand {
        program: "timeout".to_owned(),
        args: words.split(' ').chain(dev).map(str::to_owned).collect(),
        current_dir: Some(root),
        env: Vec::new(),
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.code, Some(0), "{text}");
    let last: serde_json::Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    assert_eq!(last["type"], "run_finished", "{text}");
    assert_eq!(last["status"], "succeeded", "{text}");
}

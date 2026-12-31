//! MG-REQ-0158: every input of the fuzz corpora is read again on each pull request, so one
//! that crashed once never crashes again. The parsers of public crates get it as the fuzz
//! targets give it; those private to the binary get it through the binary.

use std::path::{Path, PathBuf};

use mergus_ports::real::{RealFileSystem, RealProcess};
use mergus_ports::{FileSystem, Process, ProcessCommand};

use crate::support::{declare, new_project};
use mergus_sim::WrittenModel;

#[cfg(test)]
#[path = "../../../../fuzz/src/inputs.rs"]
mod inputs;

/// What a fuzz target does with an input.
type Target = fn(&[u8]);

/// The inputs of the corpus of `target`, each with its path.
#[cfg(test)]
fn corpus(target: &str) -> Vec<(PathBuf, Vec<u8>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let directory = root.join("fuzz").join("corpus").join(target);
    let inputs = RealFileSystem.list_dir(&directory).unwrap();
    assert!(!inputs.is_empty(), "the corpus of `{target}` is empty");
    inputs
        .into_iter()
        .map(|path| {
            let bytes = RealFileSystem.read(&path).unwrap();
            (path, bytes)
        })
        .collect()
}

/// Runs the binary with `args` in `root`, its user directories being under `home`, and fails
/// when it panicked: a selection or a file it refuses is a right answer to a bad input.
#[cfg(test)]
fn refuses_or_accepts(root: &Path, home: &Path, args: &[&str], input: &Path) {
    let home = home.display().to_string();
    let variable = |name: &str| (name.to_owned(), home.clone());
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env: ["HOME", "XDG_CONFIG_HOME", "APPDATA"]
            .map(variable)
            .to_vec(),
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        matches!(output.code, Some(0 | 1)),
        "{}: {:?}\n{stderr}",
        input.display(),
        output.code
    );
}

#[test]
fn mg_req_0158_corpora_replay() {
    let targets: [(&str, Target); 4] = [
        ("http_json", inputs::http_json),
        ("menura_documents", inputs::menura_documents),
        ("polars_arrow", inputs::polars_arrow),
        ("project_toml", inputs::project_toml),
    ];
    for (target, read) in targets {
        for (path, bytes) in corpus(target) {
            let outcome = std::panic::catch_unwind(|| read(&bytes));
            assert!(outcome.is_ok(), "`{target}` panics on {}", path.display());
        }
    }
}

#[test]
fn mg_req_0158_corpora_replay_through_the_binary() {
    let root = new_project("corpus");
    let orders = "SELECT 1 AS id\n";
    let orders = WrittenModel::sql("intermediate.orders", &[], &["id: int32"], orders);
    declare(&root, &[orders]);
    let home = root.with_file_name("home");
    RealFileSystem.create_dir_all(&home).unwrap();
    for (path, bytes) in corpus("selectors") {
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        let (words, exclude) = text.split_once('\n').unwrap_or((&text, ""));
        let mut args = vec!["ls", "--", words];
        if !exclude.is_empty() {
            args.splice(1..1, ["--exclude", exclude]);
        }
        refuses_or_accepts(&root, &home, &args, &path);
    }
    let config = home.join("mergus");
    RealFileSystem.create_dir_all(&config).unwrap();
    for (path, bytes) in corpus("user_toml") {
        RealFileSystem
            .write(&config.join("config.toml"), &bytes)
            .unwrap();
        refuses_or_accepts(&root, &home, &["plan"], &path);
    }
}

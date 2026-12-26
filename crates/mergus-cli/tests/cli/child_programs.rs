//! MG-REQ-1067: with the real binary, no program Mergus starts gets a secret. Menura gets the
//! allowlist alone, and `git` the person's own configuration.

#![cfg(test)]
#![cfg(unix)]

use std::path::Path;

use mergus_ports::real::{RealEnvironment, RealFileSystem, RealProcess};
use mergus_ports::{Environment, FileSystem, Process, ProcessCommand};
use mergus_security::SecretRef;

use crate::new_rows_run::can_publish;
use crate::support::{new_project, write};

/// The variables with a secret that Mergus itself runs with.
fn secrets() -> [String; 4] {
    [
        SecretRef::from_name("shop").unwrap().variable(),
        "AWS_SECRET_ACCESS_KEY".to_owned(),
        "AZURE_CLIENT_SECRET".to_owned(),
        "PGPASSWORD".to_owned(),
    ]
}

/// A variable of the person, which is no secret.
const OWN: &str = "GIT_AUTHOR_NAME";

/// Writes the program `name` to `folder`: it notes its environment in `<name>.env` beside it,
/// then runs the `name` of this machine.
fn noting(folder: &Path, name: &str, path: &str) {
    let real = path.split(':').map(|entry| Path::new(entry).join(name));
    let real = real
        .into_iter()
        .find(|file| RealFileSystem.read(file).is_ok())
        .unwrap();
    let file = folder.join(name);
    let (note, real) = (folder.join(format!("{name}.env")), real.display());
    let env = "/usr/bin/env";
    write(
        &file,
        &format!(
            "#!/bin/sh\n{env} >> '{}'\nexec '{real}' \"$@\"\n",
            note.display()
        ),
    );
    let command = ProcessCommand {
        program: "/bin/chmod".to_owned(),
        args: vec!["755".to_owned(), file.display().to_string()],
        ..ProcessCommand::default()
    };
    assert_eq!(RealProcess.run(&command).unwrap().code, Some(0));
}

/// Runs `mergus <args>` in `root` with the secrets and with `folder` first on `PATH`.
fn mergus(root: &Path, folder: &Path, path: &str, args: &[&str]) {
    let secrets = secrets().into_iter();
    let mut env: Vec<_> = secrets.map(|name| (name, "hunter2".to_owned())).collect();
    env.push((OWN.to_owned(), "Ana".to_owned()));
    env.push(("PATH".to_owned(), format!("{}:{path}", folder.display())));
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env,
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    // The promotion of a project outside a repository is refused, once `git` said so.
    let expected = i32::from(args[0] == "promote");
    assert_eq!(output.code, Some(expected), "{args:?}: {stderr}");
}

#[test]
fn mg_req_1067_child_programs_get_no_secret() {
    if !can_publish() {
        return;
    }
    let root = new_project("child-programs").join("shop");
    RealFileSystem.create_dir_all(&root).unwrap();
    let staging = "\n[environments.staging]\ngold = { profile = \"local\", location = \"gold\" }\n";
    let folder = root.join("..").join("bin");
    let path = RealEnvironment.var("PATH").unwrap();
    for name in ["menura", "git"] {
        noting(&folder, name, &path);
    }
    mergus(&root, &folder, &path, &["init", "--demo", "--yes"]);
    let toml = root.join("project.toml");
    let text = String::from_utf8(RealFileSystem.read(&toml).unwrap()).unwrap();
    write(&toml, &(text + staging));
    mergus(&root, &folder, &path, &["run"]);
    mergus(
        &root,
        &folder,
        &path,
        &["promote", "staging", "prod", "--yes"],
    );

    let noted = |name: &str| {
        let bytes = RealFileSystem.read(&folder.join(name)).unwrap();
        String::from_utf8(bytes).unwrap()
    };
    let (menura, git) = (noted("menura.env"), noted("git.env"));
    for (program, noted) in [("menura", &menura), ("git", &git)] {
        assert!(noted.contains("PATH="), "{program}: {noted}");
        assert!(!noted.contains("hunter2"), "{program}: {noted}");
    }
    assert!(!menura.contains(OWN), "{menura}");
    assert!(git.contains(OWN), "{git}");
}

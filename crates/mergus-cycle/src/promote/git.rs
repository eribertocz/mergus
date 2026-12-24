//! What Mergus asks `git` through the `Process` port: the commit a run is built from
//! (MG-REQ-1209.3), and whether a commit is on the promotion branch (MG-REQ-1225).

use std::path::Path;

use mergus_ports::{Process, ProcessCommand, ProcessOutput};

/// The program asked.
const GIT: &str = "git";

/// Runs `git <args>` in the project directory `root`; `None` when `git` cannot run.
fn git(process: &dyn Process, root: &Path, args: &[&str]) -> Option<ProcessOutput> {
    let command = ProcessCommand {
        program: GIT.to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env: Vec::new(),
        clear_env: false,
    };
    process.run(&command).ok()
}

/// The commit the project at `root` is built from when the run plans (MG-REQ-1209.3): `HEAD`,
/// when the project is in a Git work tree whose `git status --porcelain` lists no change
/// under the project directory; `None` otherwise, or when there is no `git` program.
#[must_use]
pub fn source_commit(process: &dyn Process, root: &Path) -> Option<String> {
    let status = git(process, root, &["status", "--porcelain", "--", "."])?;
    if status.code != Some(0) || !status.stdout.iter().all(u8::is_ascii_whitespace) {
        return None;
    }
    let head = git(process, root, &["rev-parse", "--verify", "HEAD"])?;
    if head.code != Some(0) {
        return None;
    }
    let commit = String::from_utf8(head.stdout).ok()?.trim().to_owned();
    (!commit.is_empty()).then_some(commit)
}

/// Whether `commit` is reachable from `refs/heads/<branch>` or
/// `refs/remotes/origin/<branch>` in the work tree of `root`, as `git merge-base
/// --is-ancestor` says (MG-REQ-1225.1). `false` outside a Git work tree, for an unknown
/// commit or branch, for a `commit` that is not hexadecimal, and when there is no `git`
/// program.
#[must_use]
pub fn on_branch(process: &dyn Process, root: &Path, commit: &str, branch: &str) -> bool {
    // A commit is hexadecimal: anything else, an option among them, is never passed to `git`.
    if commit.is_empty() || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return false;
    }
    [
        format!("refs/heads/{branch}"),
        format!("refs/remotes/origin/{branch}"),
    ]
    .iter()
    .any(|reference| {
        let args = ["merge-base", "--is-ancestor", commit, reference.as_str()];
        git(process, root, &args).is_some_and(|output| output.code == Some(0))
    })
}

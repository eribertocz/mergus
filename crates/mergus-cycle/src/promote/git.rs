//! What Mergus asks `git` through the `Process` port: the commit a run is built from
//! (MG-REQ-1209.3), and whether a commit is on the promotion branch (MG-REQ-1225).

use std::path::Path;

use mergus_ports::{Environment, Process, ProcessCommand, ProcessOutput};
use mergus_security::inherited_environment;

/// The program asked.
const GIT: &str = "git";

/// The `git` of the machine, as a caller reaches it.
#[derive(Clone, Copy)]
pub struct Git<'a> {
    /// What runs it.
    pub process: &'a dyn Process,
    /// The person's own configuration, which it gets without the secrets (MG-REQ-1067).
    pub environment: &'a dyn Environment,
}

/// Runs `git <args>` in the project directory `root`; `None` when `git` cannot run.
fn run(git: Git<'_>, root: &Path, args: &[&str]) -> Option<ProcessOutput> {
    let command = ProcessCommand {
        program: GIT.to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        current_dir: Some(root.to_path_buf()),
        env: inherited_environment(git.environment),
        clear_env: true,
    };
    git.process.run(&command).ok()
}

/// The commit the project at `root` is built from when the run plans (MG-REQ-1209.3): `HEAD`,
/// when the project is in a Git work tree whose `git status --porcelain` lists no change
/// under the project directory; `None` otherwise, or when there is no `git` program.
#[must_use]
pub fn source_commit(git: Git<'_>, root: &Path) -> Option<String> {
    let status = run(git, root, &["status", "--porcelain", "--", "."])?;
    if status.code != Some(0) || !status.stdout.iter().all(u8::is_ascii_whitespace) {
        return None;
    }
    let head = run(git, root, &["rev-parse", "--verify", "HEAD"])?;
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
pub fn on_branch(git: Git<'_>, root: &Path, commit: &str, branch: &str) -> bool {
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
        run(git, root, &args).is_some_and(|output| output.code == Some(0))
    })
}

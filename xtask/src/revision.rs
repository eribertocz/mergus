//! Reads other commits of the repository with `git`: the base of a pull request and the last
//! release. The checks that compare the working tree with one of them share it, and the way
//! they run a program, which their tests replace.

use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use crate::failure::Failure;
use crate::workspace;

/// What a program left when it ended.
pub(crate) struct Ran {
    /// Its exit code, or `None` when a signal ended it.
    pub(crate) code: Option<i32>,
    /// Its standard output, empty when the command inherits it.
    pub(crate) stdout: String,
}

/// Runs a command: [`execute`], or what a test puts in its place.
pub(crate) type Program<'a> = &'a dyn Fn(&mut Command) -> Result<Ran, Failure>;

/// Runs a command to its end. Standard error is inherited, so the developer sees it at once.
///
/// # Errors
///
/// Fails if the program cannot start or prints non-UTF-8 output.
pub(crate) fn execute(command: &mut Command) -> Result<Ran, Failure> {
    let name = command.get_program().to_string_lossy().into_owned();
    let output = command
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| Failure::new(format!("cannot run {name}: {error}")))?;
    let stdout = String::from_utf8(output.stdout)
        .map_err(|_| Failure::new(format!("{name} printed non-UTF-8")))?;
    Ok(Ran {
        code: output.status.code(),
        stdout,
    })
}

/// Makes `dir` a new, empty directory.
///
/// # Errors
///
/// Fails if what it holds cannot be removed, or it cannot be created.
pub(crate) fn empty_dir(dir: &Path) -> Result<(), Failure> {
    if dir.exists() {
        fs::remove_dir_all(dir).map_err(|error| Failure::io(dir, &error))?;
    }
    fs::create_dir_all(dir).map_err(|error| Failure::io(dir, &error))
}

/// The text of `file` at `revision`, or `None` when that commit has no such file.
///
/// # Errors
///
/// Fails if `git` cannot run, the revision does not exist or the file is not UTF-8.
pub(crate) fn file_at(root: &Path, revision: &str, file: &str) -> Result<Option<String>, Failure> {
    let listed = git(root, &["ls-tree", "--name-only", revision, "--", file])?;
    if listed.trim().is_empty() {
        return Ok(None);
    }
    git(root, &["show", &format!("{revision}:{file}")]).map(Some)
}

/// The changes since `revision`, those not committed included, as a unified diff.
///
/// # Errors
///
/// Fails if `git` cannot run or the revision does not exist.
pub(crate) fn diff(root: &Path, revision: &str) -> Result<String, Failure> {
    // The defaults a developer may have changed are those `cargo mutants --in-diff` reads.
    let args = [
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        revision,
    ];
    git(root, &args)
}

/// The paths of the files that changed since `revision`, those not committed included.
///
/// # Errors
///
/// Fails if `git` cannot run or the revision does not exist.
pub(crate) fn changed_files(root: &Path, revision: &str) -> Result<Vec<String>, Failure> {
    let args = ["diff", "--name-only", "--no-renames", revision];
    Ok(git(root, &args)?.lines().map(str::to_owned).collect())
}

/// Writes the files of `revision` in `target`, emptied first, without the fixtures of
/// `xtask`: they hold manifests named as the crates of the workspace, which would make a
/// package name ambiguous.
///
/// # Errors
///
/// Fails if `git` or `tar` cannot run, or the revision does not exist.
pub(crate) fn export(root: &Path, revision: &str, target: &Path) -> Result<(), Failure> {
    empty_dir(target)?;
    let archive = target.with_extension("tar");
    let output = format!("--output={}", archive.display());
    let fixtures = ":(exclude)xtask/fixtures";
    // The bytes of the commit: Git for Windows changes the line ends of what it writes.
    let bytes = ["-c", "core.autocrlf=false", "-c", "core.eol=lf"];
    let archive_args = ["archive", "--format=tar", &output, revision, ".", fixtures];
    git(root, &[&bytes[..], &archive_args].concat())?;
    let status = Command::new("tar")
        .arg("-xf")
        .arg(&archive)
        .current_dir(target)
        .status()
        .map_err(|error| Failure::new(format!("cannot run tar: {error}")))?;
    fs::remove_file(&archive).map_err(|error| Failure::io(&archive, &error))?;
    if status.success() {
        Ok(())
    } else {
        Err(Failure::new(format!(
            "tar cannot extract `{revision}` in {}: {status}",
            workspace::shown(target)
        )))
    }
}

/// The version of the newest release tag of `origin` and its commit, fetched when missing.
///
/// # Errors
///
/// Fails if `git` cannot run, `origin` cannot be read or it has no release tag.
pub(crate) fn last_release(root: &Path) -> Result<([u64; 3], String), Failure> {
    let tags = git(root, &["ls-remote", "--tags", "--refs", "origin"])?;
    let (version, object) =
        newest(&tags).ok_or_else(|| Failure::new("`origin` has no release tag"))?;
    let commit = format!("{object}^{{commit}}");
    if git(root, &["cat-file", "-e", &commit]).is_err() {
        // Without a destination, so that no tag is created. `--depth` only where the clone is
        // already shallow, as in CI: it would cut the history of a whole one.
        let shallow = git(root, &["rev-parse", "--is-shallow-repository"])?;
        let mut args = vec!["fetch", "--quiet", "--no-tags"];
        if shallow.trim() == "true" {
            args.push("--depth=1");
        }
        args.extend(["origin", object]);
        git(root, &args)?;
    }
    Ok((
        version,
        git(root, &["rev-parse", &commit])?.trim().to_owned(),
    ))
}

/// The newest version among the tags `v<major>.<minor>.<patch>` that `git ls-remote` lists,
/// and the object of its tag.
fn newest(tags: &str) -> Option<([u64; 3], &str)> {
    tags.lines()
        .filter_map(|line| line.split_once("\trefs/tags/v"))
        .filter_map(|(object, version)| Some((parse_version(version)?, object)))
        .max()
}

/// Reads `<major>.<minor>.<patch>`, and nothing else.
pub(crate) fn parse_version(text: &str) -> Option<[u64; 3]> {
    let numbers: Vec<u64> = text
        .split('.')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    numbers.try_into().ok()
}

/// Runs `git <args>` in `root` and returns its standard output.
///
/// # Errors
///
/// Fails if `git` cannot run, fails or prints non-UTF-8 output.
pub(crate) fn git(root: &Path, args: &[&str]) -> Result<String, Failure> {
    let Output {
        status,
        stdout,
        stderr,
    } = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|error| Failure::new(format!("cannot run git: {error}")))?;
    let command = args.join(" ");
    if !status.success() {
        return Err(Failure::new(format!(
            "`git {command}` failed: {}",
            String::from_utf8_lossy(&stderr).trim()
        )));
    }
    String::from_utf8(stdout)
        .map_err(|_| Failure::new(format!("`git {command}` printed non-UTF-8")))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::{
        changed_files, diff, execute, export, file_at, git, last_release, newest, parse_version,
    };
    use crate::workspace::tests::scratch;

    /// A new repository with one commit that holds `files`, each a path and its text.
    pub(crate) fn repository(name: &str, files: &[(&str, &str)]) -> PathBuf {
        // Two tests that run at once may use one helper, and so one name.
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let root = scratch(&format!("{name}-{count}"));
        git(&root, &["init", "--quiet"]).unwrap();
        commit(&root, files);
        root
    }

    /// Writes `files` in the repository `root` and commits everything.
    pub(crate) fn commit(root: &Path, files: &[(&str, &str)]) {
        for (path, contents) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
        git(root, &["add", "--all"]).unwrap();
        let identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"];
        let mut args = identity.to_vec();
        args.extend(["-c", "commit.gpgsign=false", "commit", "--quiet", "-m", "x"]);
        git(root, &args).unwrap();
    }

    #[test]
    fn mg_req_1549_the_last_release_is_the_newest_version() {
        let tags = "aa\trefs/tags/v0.9.0\nbb\trefs/tags/v0.10.1\ncc\trefs/tags/v0.10.0-rc.1\n\
                    dd\trefs/tags/w1.0.0\n";
        assert_eq!(newest(tags), Some(([0, 10, 1], "bb")));
        assert_eq!(newest(""), None);
        assert_eq!(parse_version("1.2"), None);
    }

    #[test]
    fn mg_req_1549_the_last_release_is_fetched_from_origin() {
        let origin = repository("revision-origin", &[("a.txt", "1\n")]);
        let root = repository("revision-clone", &[("b.txt", "1\n")]);
        let url = origin.display().to_string();
        git(&root, &["remote", "add", "origin", &url]).unwrap();
        let failure = last_release(&root).unwrap_err();
        assert_eq!(format!("{failure:?}"), "`origin` has no release tag");
        let released = git(&origin, &["rev-parse", "HEAD"]).unwrap();
        let released = released.trim();
        git(&origin, &["update-ref", "refs/tags/v0.8.0", released]).unwrap();
        commit(&origin, &[("a.txt", "2\n")]);
        for _ in 0..2 {
            let (version, commit) = last_release(&root).unwrap();
            assert_eq!((version, commit.as_str()), ([0, 8, 0], released));
        }
        let shown = file_at(&root, released, "a.txt").unwrap();
        assert_eq!(shown.as_deref(), Some("1\n"));
        assert!(!root.join(".git").join("shallow").exists());
    }

    #[test]
    fn mg_req_0199_the_base_is_read_with_git() {
        let root = repository("revision-base", &[("a.txt", "1\n"), ("dir/b.txt", "1\n")]);
        fs::write(root.join("a.txt"), "2\n").unwrap();
        assert_eq!(
            file_at(&root, "HEAD", "a.txt").unwrap().as_deref(),
            Some("1\n")
        );
        assert!(file_at(&root, "HEAD", "c.txt").unwrap().is_none());
        assert!(file_at(&root, "no-such-revision", "a.txt").is_err());
        assert_eq!(changed_files(&root, "HEAD").unwrap(), ["a.txt"]);
        let changes = diff(&root, "HEAD").unwrap();
        assert!(
            changes.contains("+++ b/a.txt\n") && changes.contains("\n-1\n+2\n"),
            "{changes}"
        );
    }

    #[test]
    fn mg_req_1549_a_commit_is_exported_without_the_fixtures() {
        let files = [("a.txt", "1\n"), ("xtask/fixtures/Cargo.toml", "")];
        let root = repository("revision-export", &files);
        // As Git for Windows is set up: it writes `\r\n` in the files it checks out.
        git(&root, &["config", "core.autocrlf", "true"]).unwrap();
        fs::write(root.join("a.txt"), "2\n").unwrap();
        let target = root.join("target").join("copy");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("old.txt"), "").unwrap();
        export(&root, "HEAD", &target).unwrap();
        assert_eq!(fs::read_to_string(target.join("a.txt")).unwrap(), "1\n");
        assert!(!target.join("xtask").join("fixtures").exists());
        assert!(!target.join("old.txt").exists());
        assert!(!target.with_extension("tar").exists());
        assert!(export(&root, "no-such-revision", &target).is_err());
    }

    #[test]
    fn mg_req_0109_a_program_leaves_its_code_and_output() {
        let ran = execute(Command::new("git").arg("--version")).unwrap();
        assert_eq!(ran.code, Some(0));
        assert!(ran.stdout.starts_with("git version"));
        assert!(execute(&mut Command::new("no-such-program")).is_err());
    }
}

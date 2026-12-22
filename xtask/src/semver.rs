//! `cargo xtask semver-checks`: the public Rust API of the crates that publish a contract
//! trait, compared with the last release tag (MG-REQ-1549).

use std::path::Path;
use std::process::{Command, Stdio};

use crate::failure::Failure;
use crate::revision::Program;
use crate::{revision, workspace};

/// The crates whose public API third parties build on.
const CRATES: [&str; 2] = ["mergus-adapter", "mergus-certify"];

/// Compares the API of [`CRATES`] at `HEAD` with that of the last release. A breaking change
/// fails unless the workspace has a newer major version (MG-REQ-1796).
///
/// # Errors
///
/// Fails if an argument is given, the last release cannot be read or the API breaks.
pub(crate) fn run(root: &Path, args: &[String], program: Program<'_>) -> Result<String, Failure> {
    if !args.is_empty() {
        return Err(Failure::new("usage: cargo xtask semver-checks"));
    }
    let (released, commit) = revision::last_release(root)?;
    let manifest = workspace::read(&root.join("Cargo.toml"))?;
    let current = current_version(&manifest)?;
    let dir = root.join("target").join("semver");
    let [baseline, head] = ["baseline", "head"].map(|name| dir.join(name));
    revision::export(root, &commit, &baseline)?;
    revision::export(root, "HEAD", &head)?;
    let mut command = Command::new("cargo");
    command
        .args(["semver-checks", "--baseline-root"])
        .arg(&baseline)
        .args(["--release-type", release_type(released, current)])
        // `cargo semver-checks` skips a crate that is not published, unless it is named.
        .args(CRATES.into_iter().flat_map(|name| ["--package", name]))
        .current_dir(&head)
        .stdout(Stdio::inherit());
    let [major, minor, patch] = released;
    match program(&mut command)?.code {
        Some(0) => Ok(format!(
            "semver-checks: {} keep the API of v{major}.{minor}.{patch}",
            CRATES.join(" and ")
        )),
        code => Err(Failure::new(format!(
            "check `semver-checks` failed ({code:?}) against v{major}.{minor}.{patch}: only a \
             major version may break the public API (MG-REQ-1796)"
        ))),
    }
}

/// The version of the workspace, `[workspace.package] version` of its `Cargo.toml`.
fn current_version(manifest: &str) -> Result<[u64; 3], Failure> {
    let table: toml::Table = manifest
        .parse()
        .map_err(|error| Failure::new(format!("Cargo.toml: {error}")))?;
    table
        .get("workspace")
        .and_then(|workspace| workspace.get("package")?.get("version")?.as_str())
        .and_then(revision::parse_version)
        .ok_or_else(|| Failure::new("Cargo.toml has no version `<major>.<minor>.<patch>`"))
}

/// What the change of version allows. Before 1.0 Cargo lets a minor version break the API, and
/// MG-REQ-1796 does not, so the type is always given.
fn release_type(released: [u64; 3], current: [u64; 3]) -> &'static str {
    if current[0] > released[0] {
        "major"
    } else {
        "minor"
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::{CRATES, current_version, release_type, run};
    use crate::failure::Failure;
    use crate::revision::tests::repository;
    use crate::revision::{Program, Ran, execute};
    use crate::workspace;

    /// Runs `git <args>` in `root`.
    fn git(root: &std::path::Path, args: &[&str]) -> String {
        let ran = execute(Command::new("git").args(args).current_dir(root)).unwrap();
        assert_eq!(ran.code, Some(0), "{args:?}");
        ran.stdout.trim().to_owned()
    }

    #[test]
    fn mg_req_1549_the_named_crates_are_compared_with_the_last_release() {
        let manifest = "[workspace.package]\nversion = \"0.9.0\"\n";
        let root = repository("semver", &[("Cargo.toml", manifest)]);
        let url = root.display().to_string();
        git(&root, &["remote", "add", "origin", &url]);
        let head = git(&root, &["rev-parse", "HEAD"]);
        git(&root, &["update-ref", "refs/tags/v0.8.0", &head]);
        let compare = |code: i32| {
            let program = |command: &mut Command| {
                let args: Vec<_> = command
                    .get_args()
                    .map(|arg| arg.to_string_lossy())
                    .collect();
                assert_eq!(args[3..5], ["--release-type", "minor"]);
                for name in CRATES {
                    assert!(args.windows(2).any(|pair| pair == ["--package", name]));
                }
                for name in ["baseline", "head"] {
                    let copy = root.join("target").join("semver").join(name);
                    assert!(copy.join("Cargo.toml").is_file());
                }
                Ok(Ran {
                    code: Some(code),
                    stdout: String::new(),
                })
            };
            run(&root, &[], &program)
        };
        assert!(compare(0).unwrap().ends_with("keep the API of v0.8.0"));
        assert!(format!("{:?}", compare(1).unwrap_err()).contains("against v0.8.0"));
        let never: Program<'_> = &|_| -> Result<Ran, Failure> { panic!("nothing runs") };
        let failure = run(&root, &["--other".to_owned()], never).unwrap_err();
        assert_eq!(format!("{failure:?}"), "usage: cargo xtask semver-checks");
    }

    #[test]
    fn mg_req_1549_only_a_major_version_may_break() {
        assert_eq!(release_type([0, 8, 0], [0, 9, 0]), "minor");
        assert_eq!(release_type([0, 13, 0], [1, 0, 0]), "major");
        assert_eq!(release_type([1, 2, 0], [1, 3, 0]), "minor");
    }

    #[test]
    fn mg_req_1549_the_version_is_that_of_the_workspace() {
        let root = workspace::root().unwrap();
        let manifest = workspace::read(&root.join("Cargo.toml")).unwrap();
        let [major, minor, patch] = current_version(&manifest).unwrap();
        assert_eq!(
            format!("{major}.{minor}.{patch}"),
            env!("CARGO_PKG_VERSION")
        );
        assert!(current_version("[workspace]\n").is_err());
    }

    #[test]
    fn mg_req_1549_the_adapter_contract_is_compared() {
        let root = workspace::root().unwrap();
        assert!(CRATES.contains(&"mergus-adapter"));
        for name in CRATES {
            let source = root.join("crates").join(name).join("src");
            let published = workspace::rust_files(&source)
                .unwrap()
                .iter()
                .any(|file| workspace::read(file).unwrap().contains("\npub trait "));
            assert!(published, "`{name}` publishes no contract trait");
        }
    }
}

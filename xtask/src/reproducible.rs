//! `cargo xtask reproducible-build`: two builds of the same commit produce identical release
//! binaries (MG-REQ-0113, MG-REQ-0108).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use sha2::{Digest, Sha256};

use crate::failure::Failure;
use crate::revision;
use crate::revision::Program;

/// The two directories of the builds. Their names differ in length too, since a path that
/// reaches the binary moves what follows it.
const BUILDS: [&str; 2] = ["first", "second-build"];

/// Builds the release binary twice, compares both and returns what it found. With
/// `--base <revision>` it does so only when the changes since that commit can alter the build.
///
/// # Errors
///
/// Fails if a build fails or the two binaries differ.
pub(crate) fn run(root: &Path, args: &[String], program: Program<'_>) -> Result<String, Failure> {
    match args {
        [] => check(root, program),
        [flag, base] if flag == "--base" => {
            let changed = revision::changed_files(root, base)?;
            if changed.iter().any(|path| alters_the_build(path)) {
                check(root, program)
            } else {
                Ok(
                    "reproducible-build: no lock file, toolchain or build script changed, \
                    nothing to build"
                        .to_owned(),
                )
            }
        }
        _ => Err(Failure::new(
            "usage: cargo xtask reproducible-build [--base <revision>]",
        )),
    }
}

/// Whether a change of `path` calls for the check: the root lock file, the toolchain or a
/// build script.
fn alters_the_build(path: &str) -> bool {
    matches!(path, "Cargo.lock" | "rust-toolchain.toml")
        || Path::new(path)
            .file_name()
            .is_some_and(|name| name == "build.rs")
}

/// Builds `HEAD` in two new directories, each with its own empty target directory, and
/// compares the SHA-256 of the binaries.
fn check(root: &Path, program: Program<'_>) -> Result<String, Failure> {
    let base = root.join("target").join("reproducible");
    revision::empty_dir(&base)?;
    // Both before the first build, so that a commit made meanwhile changes neither.
    for name in BUILDS {
        revision::export(root, "HEAD", &base.join(name))?;
    }
    let [first, second] = BUILDS.map(|name| {
        let source = base.join(name);
        let target = source.join("target");
        let hash = sha256(&release_build(&source, &target, program)?)?;
        // The two builds of DuckDB may not fit together on the disk of a runner.
        fs::remove_dir_all(&target).map_err(|error| Failure::io(&target, &error))?;
        Ok(hash)
    });
    let (first, second): (String, String) = (first?, second?);
    if first == second {
        return Ok(format!(
            "reproducible-build: both binaries have the SHA-256 {first}"
        ));
    }
    Err(Failure::new(format!(
        "check `reproducible-build` failed: two builds of one commit differ\n  {}: {first}\n  \
         {}: {second}",
        BUILDS[0], BUILDS[1]
    )))
}

/// Builds the release binary of the sources in `source` and returns its path.
fn release_build(source: &Path, target: &Path, program: Program<'_>) -> Result<PathBuf, Failure> {
    // DuckDB puts the path of some of its sources, in the target directory, in its messages. The
    // release builds in one fixed directory; here each directory gets one name.
    let map = format!("-ffile-prefix-map={}=.", source.display());
    let mut command = Command::new("cargo");
    command
        .args(["build", "--release", "--locked", "--package", "mergus-cli"])
        .env("CARGO_TARGET_DIR", target)
        .env("CFLAGS", &map)
        .env("CXXFLAGS", &map)
        .current_dir(source)
        .stdout(Stdio::inherit());
    let code = program(&mut command)?.code;
    if code != Some(0) {
        return Err(Failure::new(format!("the release build failed: {code:?}")));
    }
    let name = format!("mergus{}", std::env::consts::EXE_SUFFIX);
    Ok(target.join("release").join(name))
}

/// The SHA-256 of a file, in hexadecimal.
fn sha256(path: &Path) -> Result<String, Failure> {
    let bytes = fs::read(path).map_err(|error| Failure::io(path, &error))?;
    Ok(Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    use super::{alters_the_build, run};
    use crate::failure::Failure;
    use crate::revision::Ran;
    use crate::revision::tests::repository;

    #[test]
    fn mg_req_0108_the_changes_that_alter_the_build() {
        for path in [
            "Cargo.lock",
            "rust-toolchain.toml",
            "crates/mergus-cli/build.rs",
        ] {
            assert!(alters_the_build(path), "{path}");
        }
        for path in [
            "fuzz/Cargo.lock",
            "README.md",
            "crates/mergus-cli/src/build.rs.md",
        ] {
            assert!(!alters_the_build(path), "{path}");
        }
    }

    /// Runs the check on a repository whose lock file changes when `locked` says so, with a
    /// `cargo build` that writes what `binary` gives for the source directory.
    fn on_change(
        args: &[&str],
        locked: bool,
        binary: fn(&Path) -> Option<String>,
    ) -> (Result<String, Failure>, usize) {
        let root = repository("reproducible", &[("Cargo.lock", ""), ("a.rs", "")]);
        fs::write(root.join(if locked { "Cargo.lock" } else { "a.rs" }), "x").unwrap();
        let builds = Cell::new(0);
        let program = |command: &mut Command| {
            builds.set(builds.get() + 1);
            let source = command.get_current_dir().unwrap();
            assert!(source.join("a.rs").is_file());
            let target = source.join("target");
            assert!(!target.exists(), "the target directory is not empty");
            let env: Vec<_> = command.get_envs().collect();
            assert!(env.contains(&("CARGO_TARGET_DIR".as_ref(), Some(target.as_os_str()))));
            let map = format!("-ffile-prefix-map={}=.", source.display());
            for flags in ["CFLAGS", "CXXFLAGS"] {
                assert!(
                    env.contains(&(flags.as_ref(), Some(map.as_ref()))),
                    "{flags}"
                );
            }
            let release = target.join("release");
            fs::create_dir_all(&release).unwrap();
            let name = format!("mergus{}", std::env::consts::EXE_SUFFIX);
            let binary = binary(source);
            if let Some(binary) = &binary {
                fs::write(release.join(name), binary).unwrap();
            }
            Ok(Ran {
                code: Some(i32::from(binary.is_none())),
                stdout: String::new(),
            })
        };
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        (run(&root, &args, &program), builds.get())
    }

    #[test]
    fn mg_req_0113_binaries_are_compared_by_their_sha256() {
        let (found, builds) = on_change(&[], false, |_| Some("abc".to_owned()));
        assert_eq!(
            found.unwrap(),
            "reproducible-build: both binaries have the SHA-256 \
             ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(builds, 2);
        let (found, _) = on_change(&[], false, |source| Some(source.display().to_string()));
        let failure = format!("{:?}", found.unwrap_err());
        assert!(failure.contains("two builds of one commit differ"));
        assert!(on_change(&[], false, |_| None).0.is_err());
    }

    #[test]
    fn mg_req_0108_a_pull_request_builds_only_what_can_differ() {
        let same = |_: &Path| Some("abc".to_owned());
        let (found, builds) = on_change(&["--base", "HEAD"], false, same);
        assert!(found.unwrap().ends_with("nothing to build"));
        assert_eq!(builds, 0);
        let (found, builds) = on_change(&["--base", "HEAD"], true, same);
        assert!(found.unwrap().contains("SHA-256"));
        assert_eq!(builds, 2);
        let failure = on_change(&["--other", "HEAD"], true, same).0.unwrap_err();
        assert!(format!("{failure:?}").starts_with("usage: cargo xtask reproducible-build"));
    }
}

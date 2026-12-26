//! Tests of how CI spares the platform's runners (MG-REQ-0136): the simulation of a pull
//! request on Linux only, one integration test binary per crate, optimized dependencies, the
//! cached Menura, time limits, cache saves and the shared build cache.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::{ALL_BUT_SIMULATION, PARTS, all_but_simulation, integration_tests};
use crate::ci::STEPS;
use crate::workspace;

fn read(path: &[&str]) -> String {
    let root = workspace::root().unwrap();
    let path = path.iter().fold(root, |path, part| path.join(part));
    workspace::read(&path).unwrap()
}

fn ci() -> String {
    read(&[".github", "workflows", "ci.yml"])
}

fn ci_part() -> String {
    read(&[".github", "actions", "ci-part", "action.yml"])
}

fn menura() -> String {
    read(&[".github", "actions", "menura", "action.yml"])
}

/// Every workflow of `.github/workflows/`.
fn workflows() -> Vec<(PathBuf, String)> {
    let dir = workspace::root().unwrap().join(".github").join("workflows");
    let mut paths: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let text = workspace::read(&path).unwrap();
            (path, text)
        })
        .collect()
}

/// The jobs of a workflow, as `(id, lines)`.
fn jobs(workflow: &str) -> Vec<(String, Vec<String>)> {
    let mut jobs: Vec<(String, Vec<String>)> = Vec::new();
    let body = workflow.split_once("\njobs:\n").unwrap().1;
    for line in body.lines() {
        let id = line
            .strip_prefix("  ")
            .filter(|rest| !rest.starts_with(' ') && !rest.starts_with('#'))
            .and_then(|rest| rest.strip_suffix(':'));
        match (id, jobs.last_mut()) {
            (Some(id), _) => jobs.push((id.to_owned(), Vec::new())),
            (None, Some((_, lines))) => lines.push(line.to_owned()),
            (None, None) => {}
        }
    }
    jobs
}

/// The steps of a workflow or action, each with its lines.
fn steps(text: &str) -> Vec<String> {
    let mut steps: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.trim_start().starts_with("- name: ") {
            steps.push(String::new());
        }
        if let Some(step) = steps.last_mut() {
            step.push_str(line);
            step.push('\n');
        }
    }
    steps
}

#[test]
fn mg_req_0136_simulation_runs_on_linux_only_for_pull_requests() {
    let expected: Vec<&str> = STEPS
        .into_iter()
        .filter(|step| *step != "simulation")
        .collect();
    assert_eq!(all_but_simulation().collect::<Vec<_>>(), expected);
    assert_eq!(ALL_BUT_SIMULATION, "all-but-simulation");
    let workflow = ci();
    let jobs = jobs(&workflow);
    let job = |id: &str| {
        jobs.iter()
            .find(|(other, _)| other == id)
            .map(|(_, lines)| lines.clone())
            .unwrap()
    };
    let single = job("ci-single");
    assert!(single.contains(&"        os: [macos-latest, windows-latest]".to_owned()));
    assert!(single.contains(
        &"          part: ${{ github.event_name == 'pull_request' && 'all-but-simulation' || 'all' }}"
            .to_owned()
    ));
    let linux = job("ubuntu-simulation");
    assert!(linux.contains(&"    runs-on: ubuntu-latest".to_owned()));
    assert!(
        !linux.iter().any(|line| line.starts_with("    if:")),
        "the Linux simulation does not run on every pull request"
    );
    let action = ci_part();
    assert!(action.contains("          cargo xtask ci --part \"$PART\"\n"));
    assert!(action.contains(
        "save-if: ${{ github.ref == 'refs/heads/main' && contains(fromJSON('[\"checks\", \
         \"traceability\", \"simulation-1\", \"all\"]'), inputs.part) }}"
    ));
}

/// The crates of the workspace, as their directories under `crates/`.
fn crate_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(root.join("crates"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.join("Cargo.toml").is_file())
        .collect();
    dirs.sort();
    dirs
}

#[test]
fn mg_req_0136_one_integration_test_binary_per_crate() {
    let root = workspace::root().unwrap();
    let crates = crate_dirs(&root);
    for dir in &crates {
        let tests = dir.join("tests");
        let Ok(entries) = fs::read_dir(&tests) else {
            continue;
        };
        let mut binaries = Vec::new();
        for entry in entries {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            assert!(
                !(path.is_file() && name.ends_with(".rs")),
                "`{}` is an integration test binary of its own",
                path.display()
            );
            if path.join("main.rs").is_file() {
                binaries.push(name);
            }
        }
        assert!(
            binaries.len() <= 1,
            "`{}` has the integration test binaries {binaries:?}",
            dir.display()
        );
        let manifest = workspace::read(&dir.join("Cargo.toml")).unwrap();
        assert!(!manifest.contains("[[test]]"), "`{}`", dir.display());
    }
    let tests = integration_tests(&root).unwrap();
    let names: BTreeSet<&str> = tests.iter().map(|test| test.name.as_str()).collect();
    assert_eq!(names.len(), tests.len(), "two crates name a binary alike");
    assert!(tests.len() <= crates.len());
    assert!(names.contains("cycle") && names.contains("cli"));
}

#[test]
fn mg_req_0136_dependencies_are_optimized_not_the_workspace() {
    let manifest = read(&["Cargo.toml"]);
    assert!(manifest.contains("\n[profile.dev.package.\"*\"]\nopt-level = 2\n"));
    let dev = manifest
        .split("\n[profile.dev]\n")
        .nth(1)
        .unwrap()
        .split("\n[")
        .next()
        .unwrap();
    assert!(
        !dev.contains("opt-level"),
        "the workspace's crates are optimized"
    );
    assert!(!manifest.contains("[profile.test"));
    assert!(ci().contains("\n  CARGO_PROFILE_DEV_DEBUG: 0\n"));
}

#[test]
fn mg_req_0136_menura_is_restored_from_cache() {
    let action = menura();
    let steps = steps(&action);
    assert!(steps[0].starts_with("    - name: Restore Menura\n"));
    assert!(steps[0].contains("      uses: actions/cache/restore@"));
    assert!(steps[0].contains("        key: menura-${{ runner.os }}-${{ inputs.version }}\n"));
    assert!(steps[1].starts_with("    - name: Install Menura\n"));
    assert!(steps[1].contains("      if: steps.menura-cache.outputs.cache-hit != 'true'\n"));
    // MG-REQ-0221.3: the archive is checked before it is opened.
    let checked = steps[1].find(r#"if [ "$found" != "$sha256" ]"#).unwrap();
    assert!(checked < steps[1].find("tar -xzf").unwrap());
    assert!(checked < steps[1].find("tar.exe\" -xf").unwrap());
    assert!(steps[2].starts_with("    - name: Save Menura\n"));
    assert!(steps[2].contains(
        "      if: steps.menura-cache.outputs.cache-hit != 'true' && github.ref == \
         'refs/heads/main'\n"
    ));
    let workflow = ci();
    let part = ci_part();
    for text in [&workflow, &part] {
        assert!(
            !text.contains("cargo install"),
            "Menura is built at every run"
        );
    }
    assert_eq!(
        workflow.matches("uses: ./.github/actions/menura\n").count(),
        4
    );
    assert!(part.contains("      uses: ./.github/actions/menura\n"));
    assert!(part.contains("        version: ${{ env.MENURA_VERSION }}\n"));
    let pin = read(&["crates", "mergus-contracts", "src", "names.rs"]);
    let version = pin
        .lines()
        .find_map(|line| line.strip_prefix("pub const MENURA_VERSION: &str = \""))
        .unwrap()
        .trim_end_matches("\";");
    assert!(workflow.contains(&format!("\n  MENURA_VERSION: {version}\n")));
}

#[test]
fn mg_req_0136_every_job_has_a_time_limit() {
    for (path, workflow) in workflows() {
        for (id, lines) in jobs(&workflow) {
            let reusable = lines.iter().any(|line| line.starts_with("    uses: "));
            let limited = lines
                .iter()
                .any(|line| line.starts_with("    timeout-minutes: "));
            assert!(
                reusable || limited,
                "the job `{id}` of `{}` has no time limit",
                path.display()
            );
        }
    }
}

#[test]
fn mg_req_0136_caches_are_saved_on_main_only() {
    for text in [ci(), ci_part(), menura()] {
        assert!(
            !text.contains("uses: actions/cache@"),
            "a cache saves on every run"
        );
        for step in steps(&text) {
            let saves = step.contains("uses: actions/cache/save@")
                || step.contains("uses: Swatinem/rust-cache@");
            if !saves {
                continue;
            }
            let on_main = step.contains("github.ref == 'refs/heads/main'")
                || step.contains("          save-if: false\n");
            assert!(on_main, "a step saves a cache outside `main`: {step}");
        }
    }
}

/// The steps of `ci.yml` and of the action `ci-part` that use rust-cache.
fn build_caches() -> Vec<String> {
    [ci(), ci_part()]
        .iter()
        .flat_map(|text| steps(text))
        .filter(|step| step.contains("uses: Swatinem/rust-cache@"))
        .collect()
}

#[test]
fn mg_req_0136_every_build_cache_is_shared() {
    let caches = build_caches();
    for step in &caches {
        let shared = [
            "ci-tests",
            "ci-simulation",
            // Builds no other job has: with coverage, and of the release profile.
            "ci-coverage",
            "ci-benchmarks",
            // Of the static builds in Alpine, and of the fuzz targets with their sanitizer.
            "ci-musl-${{ matrix.target }}",
            "ci-fuzz",
            "${{ steps.mode.outputs.cache }}",
        ]
        .iter()
        .any(|key| step.contains(&format!("shared-key: {key}-{PROFILE_HASH}\n")));
        assert!(shared, "a cache is not shared: {step}");
    }
    assert_eq!(caches.len(), 8);
}

/// The hash of the build profiles: those of the root `Cargo.toml` and the Cargo configuration.
const PROFILE_HASH: &str = "${{ hashFiles('Cargo.toml', '.cargo/config.toml') }}";

/// #837: rust-cache v2.9.3 ignores `key` when `shared-key` is set, so the hash of the build
/// profiles goes into `shared-key`, and no step sets the ignored `key`.
#[test]
fn mg_req_0166_build_cache_key_follows_the_profile() {
    for step in build_caches() {
        let shared = step
            .lines()
            .find_map(|line| line.trim().strip_prefix("shared-key: "))
            .unwrap_or_default();
        assert!(
            shared.ends_with(&format!("-{PROFILE_HASH}")),
            "a build cache ignores the build profile: {step}"
        );
        assert!(
            !step.lines().any(|line| line.trim().starts_with("key: ")),
            "a build cache sets `key`, which rust-cache ignores: {step}"
        );
    }
}

#[test]
fn mg_req_0166_each_linux_part_restores_what_it_builds() {
    let action = ci_part();
    let groups = [
        ("checks", "ci-checks"),
        ("test-units", "ci-tests"),
        ("test-binaries", "ci-tests"),
        ("test-others", "ci-tests"),
        ("traceability", "ci-tests"),
        ("simulation-1", "ci-simulation"),
        ("simulation-2", "ci-simulation"),
        ("simulation-3", "ci-simulation"),
        ("simulation-4", "ci-simulation"),
        ("simulation-5", "ci-simulation"),
    ];
    assert_eq!(
        groups.map(|(part, _)| part).iter().collect::<BTreeSet<_>>(),
        PARTS.iter().collect::<BTreeSet<_>>()
    );
    let patterns = [
        ("checks)", "ci-checks"),
        ("test-*|traceability)", "ci-tests"),
        ("simulation-*)", "ci-simulation"),
        ("*)", "ci"),
    ];
    for (pattern, cache) in patterns {
        let line = format!("{pattern} echo \"cache={cache}\" >> \"$GITHUB_OUTPUT\" ;;");
        assert!(action.contains(&line), "no line `{line}`");
    }
    for (part, cache) in groups {
        let (_, matched) = patterns
            .iter()
            .find(|(pattern, _)| glob(pattern.trim_end_matches(')'), part))
            .unwrap();
        assert_eq!(*matched, cache, "the part `{part}` restores `{matched}`");
    }
}

/// Whether `part` matches the `case` pattern `pattern`, whose alternatives are separated by
/// `|` and may end with `*`.
fn glob(pattern: &str, part: &str) -> bool {
    pattern.split('|').any(|one| match one.strip_suffix('*') {
        Some(prefix) => part.starts_with(prefix),
        None => one == part,
    })
}

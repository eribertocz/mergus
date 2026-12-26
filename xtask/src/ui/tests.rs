//! Tests of the checks of the interface.

use std::cell::RefCell;
use std::fs;
use std::process::Command;

use super::{EMBEDDED, UI, contains, embedded, holds, reaches, run};
use crate::failure::Failure;
use crate::revision::Ran;
use crate::support::{repository, scratch};
use crate::workspace;

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|&arg| arg.to_owned()).collect()
}

/// The commands a check runs when each ends with what `code` gives for its arguments, and what
/// the check says.
fn commands(
    check: super::super::SlowCheck,
    args: &[&str],
    code: fn(&str) -> i32,
) -> (Vec<String>, Result<String, Failure>) {
    let ran = RefCell::new(Vec::new());
    let root = repository("ui-commands", &[("ui/a.ts", "a\n")]);
    fs::write(root.join("b.rs"), "").unwrap();
    let result = check(&root, &strings(args), &|command: &mut Command| {
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_str().unwrap())
            .collect();
        let line = args.join(" ");
        let ends = code(&line);
        ran.borrow_mut().push(line);
        Ok(Ran {
            code: Some(ends),
            stdout: String::new(),
        })
    });
    (ran.into_inner(), result)
}

#[test]
fn mg_req_1438_the_check_runs_every_step_and_stops_at_a_failure() {
    let (ran, result) = commands(run, &[], |_| 0);
    assert!(result.unwrap().contains("every step passed"));
    assert_eq!(ran, UI.map(|args| args.join(" ")));
    let (ran, result) = commands(run, &[], |args| i32::from(args == "run types"));
    assert_eq!(ran.last().unwrap(), "run types");
    assert!(format!("{:?}", result.unwrap_err()).contains("run types` failed"));
}

/// The scripts of `ui/package.json` that the checks and the recipes run.
#[test]
fn mg_req_1438_every_step_is_a_script_of_the_package() {
    let root = workspace::root().unwrap();
    let package = workspace::read(&root.join("ui").join("package.json")).unwrap();
    for args in UI.iter().chain(&EMBEDDED) {
        if let ["run", script, ..] = args {
            assert!(package.contains(&format!("\"{script}\": \"")), "{script}");
        }
    }
}

#[test]
fn mg_req_1438_only_a_change_of_the_interface_calls_for_the_check() {
    for path in [
        "ui/src/page.css",
        "locales/es/ui/components.ftl",
        "crates/mergus-http/src/lib.rs",
        "xtask/src/ui/mod.rs",
        ".github/workflows/ci.yml",
    ] {
        assert!(reaches(path), "{path}");
    }
    for path in [
        "locales/es/cli/plan.ftl",
        "crates/mergus-core/ui/a.rs",
        "b.rs",
    ] {
        assert!(!reaches(path), "{path}");
    }
    for check in [run, embedded] {
        let (ran, result) = commands(check, &["--base", "HEAD"], |_| 0);
        assert_eq!(ran, Vec::<String>::new());
        assert!(result.unwrap().contains("does not reach"));
    }
}

#[test]
fn mg_req_1438_a_change_since_the_base_runs_the_check() {
    let root = repository("ui-changed", &[("ui/a.ts", "a\n")]);
    fs::write(root.join("ui/a.ts"), "b\n").unwrap();
    for check in [run, embedded] {
        let ran = RefCell::new(0);
        let result = check(&root, &strings(&["--base", "HEAD"]), &|_| {
            *ran.borrow_mut() += 1;
            Ok(Ran {
                code: Some(0),
                stdout: String::new(),
            })
        });
        assert!(!result.unwrap().contains("does not reach"));
        assert!(*ran.borrow() > 0);
    }
}

#[test]
fn mg_req_1438_another_argument_fails() {
    for check in [run, embedded] {
        let (ran, result) = commands(check, &["--other", "HEAD"], |_| 0);
        assert_eq!(ran, Vec::<String>::new());
        assert!(format!("{:?}", result.unwrap_err()).starts_with("usage: "));
    }
}

#[test]
fn mg_req_1436_the_check_builds_twice_and_tests_the_crate() {
    let (ran, result) = commands(embedded, &[], |_| 0);
    result.unwrap();
    let steps = EMBEDDED.map(|args| args.join(" "));
    assert_eq!(ran[..3], steps);
    assert_eq!(ran[3..], ["test --locked --package mergus-http"]);
    let (_, result) = commands(embedded, &[], |args| i32::from(args.starts_with("test")));
    assert!(result.is_err());
}

#[test]
fn mg_req_1436_a_binary_with_no_files_or_others_fails() {
    let root = scratch("ui-binary");
    let dist = root.join("dist");
    let binary = root.join("mergus");
    fs::write(&binary, "program").unwrap();
    let missing = || format!("{:?}", holds(&dist, &binary).unwrap_err());
    assert!(missing().contains("just ui"), "{}", missing());

    fs::create_dir_all(dist.join("assets")).unwrap();
    fs::write(dist.join("assets").join("b.js"), "").unwrap();
    assert!(missing().contains("just ui"), "{}", missing());
    fs::remove_file(dist.join("assets").join("b.js")).unwrap();
    fs::write(dist.join("index.html"), "<p>").unwrap();
    fs::write(dist.join("assets").join("a.js"), "a()").unwrap();
    assert!(holds(&dist, &binary).is_err());
    let good = "program\0assets/a.js\n3\na()index.html\n3\n<p>\0end";
    fs::write(&binary, good).unwrap();
    assert!(holds(&dist, &binary).unwrap().contains("the 2 files"));
    fs::write(dist.join("b.js"), "").unwrap();
    assert!(holds(&dist, &binary).is_err());
    fs::remove_file(dist.join("b.js")).unwrap();

    // The command looks in `ui/dist/`.
    fs::create_dir(root.join("ui")).unwrap();
    fs::rename(&dist, root.join("ui").join("dist")).unwrap();
    let args = strings(&["--binary", binary.to_str().unwrap()]);
    let result = embedded(&root, &args, &|_| panic!("nothing runs"));
    assert!(result.unwrap().contains("the 2 files"));
}

#[test]
fn mg_req_1436_a_part_is_found_anywhere() {
    assert!(contains(b"aab", b"ab"));
    assert!(contains(b"ab", b"ab"));
    assert!(!contains(b"aa", b"ab"));
    assert!(!contains(b"ab", b""));
}

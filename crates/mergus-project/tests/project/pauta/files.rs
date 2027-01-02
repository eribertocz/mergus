//! Tests of the code that a declaration names, and of the lines of what is wrong (MG-REQ-0600).

use std::path::Path;

use mergus_project::{Declaration, Rule, read_declarations};

use super::{ROOT, project};

/// A model that has the code `code` and the fields `more`.
#[cfg(test)]
fn model(code: &str, more: &str) -> String {
    format!("pauta: 1\ncode: {{duckdb: {code}}}\nname: gold.a\ncolumns: {{id: int64}}\n{more}")
}

/// The declaration of the model `text` among other files, or the rule and the line of the one thing
/// wrong in it.
#[cfg(test)]
fn read(text: &str) -> Result<Declaration, (String, Option<usize>)> {
    let system = project(&[
        ("code/models/a.model.yaml", text),
        ("code/models/a.sql", "SELECT 1 AS id"),
        ("code/models/a\\b.sql", "SELECT 1 AS id"),
        ("code/models/folder.sql/b.sql", "SELECT 1 AS id"),
        ("code/shared/a.sql", "SELECT 2 AS id"),
        ("outside.sql", "SELECT 3 AS id"),
    ]);
    let read = read_declarations(&system, Path::new(ROOT), "code", &["code/models"]).unwrap();
    match read {
        (mut declarations, faults) if faults.is_empty() => Ok(declarations.remove(0)),
        (_, faults) => match faults.as_slice() {
            [fault] => Err((fault.rule.to_string(), fault.line)),
            _ => panic!("{faults:?}"),
        },
    }
}

/// The code is a file of the project, whatever the path that names it.
#[test]
fn mg_req_0600_2_the_code_is_a_file_of_the_project() {
    for (code, sql) in [
        ("a.sql", "SELECT 1 AS id"),
        ("../shared/a.sql", "SELECT 2 AS id"),
    ] {
        let own = read(&model(code, "")).unwrap();
        assert_eq!(own.code[0].file.text, sql, "{code}");
    }
    for code in [
        "b.sql",
        "folder.sql",
        "../../outside.sql",
        "/project/code/models/a.sql",
        "'a\\b.sql'",
    ] {
        let wrong = read(&model(code, "")).unwrap_err();
        assert_eq!(wrong, ("T005".to_owned(), Some(2)), "{code}");
    }
}

/// The code of a check is no code of the model.
#[test]
fn mg_req_0600_2_the_code_of_a_check_is_not_of_the_model() {
    let check = "checks: [{type: query, name: one, code: {duckdb: ../shared/a.sql}}]\n";
    let own = read(&model("a.sql", check)).unwrap();
    let codes: Vec<_> = own.code.iter().map(|it| it.file.path.as_str()).collect();
    assert_eq!(codes, ["code/models/a.sql"]);
    let missing = model("a.sql", &check.replace("a.sql", "b.sql"));
    assert_eq!(read(&missing).unwrap_err(), ("T005".to_owned(), Some(5)));
}

/// What is wrong in a name is told at its line.
#[test]
fn mg_req_0600_4_a_wrong_name_is_told_at_its_line() {
    let other = model("a.sql", "").replace("gold.a", "gold.b");
    assert_eq!(read(&other).unwrap_err(), ("T003".to_owned(), Some(3)));
}

/// A link is the file that it leads to: one of the project, or none.
#[cfg(unix)]
#[test]
fn mg_req_0600_2_a_link_out_of_the_project_is_no_code() {
    use mergus_ports::FileSystem as _;
    use mergus_ports::real::RealFileSystem;

    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("links");
    if RealFileSystem.exists(&root).unwrap() {
        RealFileSystem.remove_dir_all(&root).unwrap();
    }
    let models = root.join("code/models");
    RealFileSystem.create_dir_all(&models).unwrap();
    let write = |name: &str, text: &str| {
        let path = root.join(name);
        RealFileSystem.write(&path, text.as_bytes()).unwrap();
    };
    write("outside.sql", "SELECT 3 AS id");
    write("code/shared.sql", "SELECT 2 AS id");
    for (target, link) in [
        ("../../outside.sql", "out.sql"),
        ("../shared.sql", "in.sql"),
    ] {
        std::os::unix::fs::symlink(target, models.join(link)).unwrap();
    }
    for (code, rules) in [("in.sql", vec![]), ("out.sql", vec![Rule::T005])] {
        write("code/models/a.model.yaml", &model(code, ""));
        let read = read_declarations(&RealFileSystem, &root, "code", &["code/models"]);
        let (_, faults) = read.unwrap();
        let found: Vec<_> = faults.iter().map(|it| it.rule).collect();
        assert_eq!(found, rules, "{code}");
    }
}

/// The files that the Python of a model includes are its own, and only that of the model has the
/// block of what it installs.
#[test]
fn mg_req_0600_2_python_includes_its_own_files() {
    let block = "# /// script\n# dependencies = []\n# ///\n";
    let read = |included: &str| {
        let text =
            model("a.py", "").replace("duckdb: a.py", "python: {file: a.py, includes: [b.py]}");
        let own = format!("{block}def model(): pass\n");
        let files = project(&[
            ("code/models/a.model.yaml", &text),
            ("code/models/a.py", &own),
            ("code/models/b.py", included),
        ]);
        read_declarations(&files, Path::new(ROOT), "code", &["code/models"]).unwrap()
    };
    let (declarations, faults) = read("x = 1\n");
    assert_eq!(faults, []);
    assert_eq!(declarations[0].code[0].includes[0].path, "code/models/b.py");
    let (_, faults) = read(&format!("x = 1\n{block}"));
    let rules: Vec<_> = faults.iter().map(|it| it.rule).collect();
    assert_eq!(rules, [Rule::T115]);
}

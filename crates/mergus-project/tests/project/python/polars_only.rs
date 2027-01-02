//! A `.py` model is Polars only (MG-REQ-0687).

use mergus_project::{LayoutError, ProjectError, PythonModelError};

use super::{lib_modules, problems, read, summary};

/// The problem of the import of `module` in the file at `path`, which means the module
/// `instead` of `lib/`.
fn meant(path: &str, at: (usize, usize), module: &str, instead: &str) -> PythonModelError {
    match foreign(path, at, module) {
        PythonModelError::ForeignImport {
            path,
            line,
            column,
            module,
            ..
        } => PythonModelError::ForeignImport {
            path,
            line,
            column,
            module,
            instead: Some(instead.to_owned()),
        },
        other => other,
    }
}

/// The problem of the import of `module` in the file at `path`.
fn foreign(path: &str, at: (usize, usize), module: &str) -> PythonModelError {
    PythonModelError::ForeignImport {
        path: path.to_owned(),
        line: at.0,
        column: at.1,
        module: module.to_owned(),
        instead: None,
    }
}

// size: one rule: what a `.py` model returns and what it imports, each accepted and refused
#[test]
fn mg_req_0687_py_model_is_polars_only() {
    // Each SQL step gives one error, at its first return; the text of a constant, of a
    // private helper and of a method is no step.
    let sql = |line: usize, step: &str| {
        (
            "MG-0644",
            Some(line),
            format!(
                "`code/models/sql_steps.py` line {line}: step `{step}` returns SQL, and a `.py` model \
                 is Polars only; write that query as a `.sql` model, and read that model here"
            ),
        )
    };
    let found = problems("sql_steps");
    assert_eq!(summary(&found), [sql(9, "totals"), sql(16, "branches")]);
    assert_eq!(found[0].path(), "code/models/sql_steps.py");
    assert_eq!(found[0].column(), None);

    // Imports of a model, wherever they are written: the standard library, `polars` and the
    // modules of `lib/`, with their submodules, are allowed.
    let lib = [("rates", "code/lib/rates"), ("slow", "code/lib/slow")];
    let path = "code/models/foreign_imports.py";
    let expected = [
        foreign(path, (2, 1), "numpy"),
        foreign(path, (5, 1), "pandas.api.types"),
        meant(path, (6, 1), ".", "rates"),
        foreign(path, (7, 1), ".shared"),
        foreign(path, (8, 1), "lib"),
        foreign(path, (12, 5), "requests"),
    ];
    assert_foreign(lib_modules::read("foreign_imports", &lib), &expected);
    let messages = summary(&expected);
    assert_eq!(
        messages[0],
        (
            "MG-0645",
            Some(2),
            "`code/models/foreign_imports.py` line 2 column 1: module `numpy` cannot be imported; \
             import only `polars`, the standard library of Python and the modules of `lib/`, by \
             name"
                .to_owned()
        )
    );
    assert_eq!(expected[0].column(), Some(1));
    // When `lib/` has the module, the fix is the right line.
    assert_eq!(
        messages[2].2,
        "`code/models/foreign_imports.py` line 6 column 1: module `.` cannot be imported; a module of \
         `lib/` is imported by name: write `import rates`"
    );
    let lib = [("helpers", "code/lib/helpers"), ("rates", "code/lib/rates")];
    let expected = [
        foreign(path, (2, 1), "numpy"),
        foreign(path, (5, 1), "pandas.api.types"),
        meant(path, (6, 1), ".", "rates"),
        foreign(path, (7, 1), ".shared"),
        meant(path, (8, 1), "lib", "helpers"),
        foreign(path, (12, 5), "requests"),
    ];
    assert_foreign(lib_modules::read("foreign_imports", &lib), &expected);
    // Without `rates` in `lib/`, its import is not allowed either.
    let without = problems("foreign_imports");
    assert_eq!(without[1], foreign(path, (3, 1), "rates"));

    // A `lib` module follows the same rule, whether a model imports it or not.
    let lib = [("foreign", "code/lib/foreign"), ("rates", "code/lib/rates")];
    let path = "code/lib/foreign.py";
    assert_foreign(
        lib_modules::read("plain", &lib),
        &[
            foreign(path, (3, 1), "scipy.stats"),
            meant(path, (4, 1), ".", "rates"),
        ],
    );
    assert!(read("sales_by_segment").is_ok());
}

/// Checks that `read` failed with exactly `expected`.
fn assert_foreign<T: std::fmt::Debug>(read: Result<T, LayoutError>, expected: &[PythonModelError]) {
    let expected: Vec<ProjectError> = expected.iter().cloned().map(ProjectError::Python).collect();
    assert!(
        matches!(&read, Err(LayoutError::Invalid(found)) if *found == expected),
        "{read:?}"
    );
}

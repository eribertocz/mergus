//! Python functions applied to rows are named (MG-REQ-0689).

use mergus_project::ProjectWarning;

use super::lib_modules::read;

/// The warning of `method` called in the file at `path`.
fn row_function(path: &str, at: (usize, usize), method: &str) -> ProjectWarning {
    ProjectWarning::RowFunction {
        path: path.to_owned(),
        line: at.0,
        column: at.1,
        method: method.to_owned(),
    }
}

#[test]
fn mg_req_0689_row_functions_warned() {
    // `slow` is a `lib` module the model imports; `rates` is one it does not.
    let lib = [("rates", "code/lib/rates"), ("slow", "code/lib/slow")];
    let model = read("row_functions", &lib).unwrap();
    let path = "code/models/row_functions.py";
    let mut found = model.warnings.clone();
    found.sort_by_key(|warning| (warning.path() != path, warning.line(), warning.column()));
    // `slow.apply`, the `apply` of `slow` and `functools.map_batches` are no Polars methods.
    // Two calls of one chain start at the same place: the outer comes first.
    assert_eq!(
        found,
        [
            row_function(path, (11, 13), "map_elements"),
            row_function(path, (12, 13), "map_batches"),
            row_function(path, (13, 13), "map_batches"),
            row_function(path, (14, 13), "map_groups"),
            row_function(path, (23, 13), "map_groups"),
            row_function(path, (24, 13), "apply"),
            row_function(path, (24, 13), "map_rows"),
            row_function(path, (25, 12), "map_groups"),
            row_function("code/lib/slow.py", (9, 31), "map_elements"),
        ]
    );
    assert_eq!(found[0].code(), "MG-0646");
    assert_eq!((found[0].line(), found[0].column()), (Some(11), Some(13)));
    assert_eq!(
        found[0].to_string(),
        "`code/models/row_functions.py` line 11 column 13: `.map_elements()` runs a Python function \
         row by row: it is slow, and its memory cannot spill to disk; use Polars expressions \
         instead"
    );

    // A model that applies none, and imports no module that does, has no warning.
    let model = read("plain", &lib).unwrap();
    assert_eq!(model.warnings, []);
}

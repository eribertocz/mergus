//! The operations on the steps of a model, which write its file.

use std::path::Path;

use mergus_cycle::{EditedModel, ReadPorts, edit_model_steps};
use mergus_ports::FileSystem;
use mergus_ports::real::RealSqlParser;
use mergus_project::{LayoutError, ProjectError, StepEdit, StepPlace, read_sql_steps};
use mergus_sim::SimFileSystem;

use super::{PATH, ROOT, project};

/// Does `edit` on `fact_sales` of `files`.
fn done(files: &SimFileSystem, edit: &StepEdit) -> Result<EditedModel, LayoutError> {
    let ports = ReadPorts {
        files,
        parser: &RealSqlParser::new(),
        python: None,
        database: None,
    };
    edit_model_steps(&ports, Path::new(ROOT), "fact_sales", edit)
}

/// The text of `fact_sales` in `files`.
fn text(files: &SimFileSystem) -> String {
    String::from_utf8(files.read(&Path::new(ROOT).join(PATH)).unwrap()).unwrap()
}

pub(super) fn add(after: Option<&str>) -> StepEdit {
    StepEdit::Add {
        place: place(after),
    }
}

fn place(after: Option<&str>) -> StepPlace {
    after.map_or(StepPlace::First, |name| StepPlace::After(name.to_owned()))
}

/// A model of one step on a raw table.
pub(super) const ONE: &str = "SELECT erp__sales.id FROM erp__sales\n";

#[test]
fn mg_req_0377_1_an_operation_writes_the_file_of_the_model() {
    let files = project(ONE);
    let edited = done(&files, &add(Some("_step1"))).unwrap();
    let written =
        "WITH _step1 AS (\n    SELECT erp__sales.id FROM erp__sales\n)\nSELECT * FROM _step1\n";
    assert_eq!(text(&files), written);
    assert_eq!(edited.steps, read_sql_steps(PATH, written).unwrap());
    assert_eq!(edited.problems, []);
    // A model with errors is written, and its errors are in the result.
    let files = project("SELECT 2 AS id\n");
    let edited = done(&files, &add(None)).unwrap();
    assert_eq!(
        text(&files),
        "WITH _step1 AS (\n    SELECT 1 AS id\n)\nSELECT 2 AS id\n"
    );
    let codes: Vec<&str> = edited.problems.iter().map(ProjectError::code).collect();
    assert_eq!(codes, ["MG-0636"]);
}

#[test]
fn mg_req_0377_8_refused_operations_write_nothing() {
    let refused = |files: &SimFileSystem, edit: &StepEdit, says: &str| {
        let before = files.read(&Path::new(ROOT).join(PATH)).unwrap();
        let Err(LayoutError::Invalid(problems)) = done(files, edit) else {
            panic!("{edit:?} was done");
        };
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].code(), "MG-0637");
        let message = problems[0].to_string();
        assert!(
            message.contains(says) && message.contains(PATH),
            "{message}"
        );
        assert_eq!(files.read(&Path::new(ROOT).join(PATH)).unwrap(), before);
    };
    refused(&project(ONE), &add(Some("small")), "no step `small`");
    let files = project(ONE);
    files
        .write(&Path::new(ROOT).join(PATH), b"SELECT '\xff'")
        .unwrap();
    refused(&files, &add(None), "it is not UTF-8");
}

//! MG-REQ-0695: the parameters of the project and of the run as arguments of a step, whose
//! annotations fit them.

use mergus_project::{
    InputSource, KnownTables, LayoutError, PythonLib, PythonModel, read_python_model,
};

use super::{MODELS, known, python};
use crate::parameters::typed;

/// The fixture `name`, read in a project with the parameters of `TYPED`.
fn read(name: &str) -> Result<PythonModel, LayoutError> {
    let found = MODELS.iter().find(|(fixture, _, _)| *fixture == name);
    let text = found.map_or("", |(_, text, _)| *text);
    let path = format!("models/{name}.py");
    let known: KnownTables = known(typed());
    let lib = PythonLib::default();
    read_python_model(&path, text.as_bytes(), &known, &lib, &python(MODELS))
}

#[test]
fn mg_req_0695_arguments_read_parameters() {
    let model = read("parameters").unwrap();
    let sources = |name: &str| -> Vec<InputSource> {
        let step = model.steps.iter().find(|step| step.name == name);
        let inputs = step.map(|step| step.inputs.clone()).unwrap_or_default();
        inputs.into_iter().map(|input| input.source).collect()
    };
    let parameter = |name: &str| InputSource::Parameter(name.to_owned());
    assert_eq!(
        sources("big"),
        [
            InputSource::Model("stg_orders".to_owned()),
            parameter("threshold"),
            parameter("countries"),
            parameter("since"),
            parameter("cutoff"),
        ]
    );
    assert_eq!(
        sources("parameters"),
        [
            InputSource::Step("big".to_owned()),
            parameter("rate"),
            parameter("label"),
            parameter("run_date"),
            parameter("run_time"),
            parameter("threshold"),
            parameter("countries"),
        ]
    );
}

#[test]
fn mg_req_0695_annotation_fits_what_the_argument_receives() {
    let Err(LayoutError::Invalid(problems)) = read("misfits") else {
        panic!("the annotations of `misfits` fit nothing");
    };
    let found: Vec<(&str, Option<usize>)> = problems
        .iter()
        .map(|problem| (problem.code(), problem.line()))
        .collect();
    assert_eq!(
        found,
        [
            ("MG-0655", Some(6)),
            ("MG-0655", Some(6)),
            ("MG-0655", Some(6)),
            ("MG-0655", Some(6)),
            ("MG-0655", Some(12)),
            ("MG-0655", Some(13)),
            // `treshold` is no parameter: the error of any argument that names nothing.
            ("MG-0620", Some(16)),
            ("MG-0655", Some(17)),
        ],
        "{problems:?}"
    );
    let message = problems[1].to_string();
    for part in ["`threshold`", "step `one`", "`pl.LazyFrame`", "`int`"] {
        assert!(message.contains(part), "{part}: {message}");
    }
    let message = problems[6].to_string();
    assert!(message.contains("did you mean `threshold`?"), "{message}");
}

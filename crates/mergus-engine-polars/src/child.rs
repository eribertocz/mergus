//! One Python child per model: its plan and its execution (MG-REQ-0679).

use mergus_contracts::text;
use std::collections::BTreeMap;
use std::path::Path;

use arrow::array::RecordBatch;
use arrow::datatypes::SchemaRef;
use mergus_ports::{
    CancelToken, Conversation, Environment, FileSystem, PortError, ProcessOutput, Python, message,
};

use crate::exchange::{Exchange, Report, Stop, misspoken};
use crate::model::prepare;
use crate::{Model, PolarsError, StepFailure, model_dir};

/// The program the child runs. It imports only the standard library, `polars` and the model.
const CHILD: &str = include_str!("child.py");

/// The plan of a model (MG-REQ-0679.2).
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    /// The schema of its result.
    pub schema: SchemaRef,
    /// The columns of each input that the optimized plan reads, in the order of the input.
    pub columns: BTreeMap<String, Vec<String>>,
}

/// The rows of one reading of an input.
pub type Rows<'a> = Box<dyn Iterator<Item = Result<RecordBatch, PortError>> + 'a>;

/// An input of a model, for execution. A plan that reads it more than once opens it again, so
/// its rows are never kept.
pub trait Input {
    /// The schema of the input.
    fn schema(&self) -> SchemaRef;

    /// Starts to read the input from its first row, only the columns at the places `columns` of
    /// its schema, in that order.
    ///
    /// # Errors
    ///
    /// Fails with the [`PortError`] of what holds the rows.
    fn read(&self, columns: &[usize]) -> Result<Rows<'_>, PortError>;
}

/// Where the result of a model goes, one batch at a time.
pub trait Output {
    /// Takes the schema of the result, once, before any row.
    ///
    /// # Errors
    ///
    /// Fails with the [`PortError`] of what keeps the rows.
    fn start(&mut self, schema: &SchemaRef) -> Result<(), PortError>;

    /// Takes the next rows of the result, of the schema given first.
    ///
    /// # Errors
    ///
    /// Fails with the [`PortError`] of what keeps the rows.
    fn write(&mut self, batch: &RecordBatch) -> Result<(), PortError>;
}

/// Returns the whole environment of the Python child of a run whose work directory is
/// `work_dir`: the allowlisted one of `mergus_security::python_command`, read from
/// `environment`, with no secret value in it (MG-REQ-0006, MG-REQ-0688.4). The caller gives it
/// to the interpreter it locates.
#[must_use]
pub fn child_environment(work_dir: &str, environment: &dyn Environment) -> Vec<(String, String)> {
    mergus_security::python_command("python3", &[], work_dir, environment).env
}

/// Plans `model` in one child: calls each step once, with an empty LazyFrame of the schema of
/// each input, and returns the schema of the result and the columns read of each input. No row
/// is read (MG-REQ-0679.2).
///
/// The child works in a fresh [`model_dir`] under `work_dir`, deleted when it ends, however it
/// ends. When `cancel` is set before the call, no child starts; when it is set while the child
/// runs, the child is killed (MG-REQ-0708).
///
/// # Errors
///
/// Fails with [`PolarsError::LoadFailed`] (`MG-0628`) when the model file raises when imported
/// or has no function named after a step, with [`PolarsError::StepFailed`] (`MG-0627`) when a
/// step raises an exception or does not return a LazyFrame, with
/// [`PolarsError::PolarsMissing`] (`MG-0629`) when the child cannot import `polars`, with
/// [`PolarsError::InvalidName`] when the model cannot name a directory, with
/// [`PolarsError::Child`] when the child stops without a report or says something that is not
/// understood, with [`PolarsError::Cancelled`] when `cancel` is set, and with
/// [`PolarsError::Port`] when the interpreter or the file system fails, or this machine cannot
/// confine the child (`MG-0649`).
pub fn plan_model(
    python: &dyn Python,
    files: &dyn FileSystem,
    model: &Model,
    inputs: &BTreeMap<String, SchemaRef>,
    work_dir: &Path,
    cancel: &CancelToken,
) -> Result<Planned, PolarsError> {
    let mut schema = Schemas::default();
    let place = Place {
        python,
        files,
        work_dir,
        cancel,
    };
    let columns = call(&place, model, "plan", inputs, &BTreeMap::new(), &mut schema)?;
    match schema.0 {
        Some(schema) => Ok(Planned { schema, columns }),
        None => Err(misspoken(model, text!("engine-polars-no-schema"))),
    }
}

/// Runs `model` in one child: calls each step once, computes the result once, and gives it to
/// `output` as it comes. Each input is read as the child asks for it, only the columns the
/// optimized plan reads, and neither process keeps an input or the result (MG-REQ-0679.3).
///
/// The child works and is cancelled as that of [`plan_model`]. When this fails, `output` may
/// have taken a part of the result.
///
/// # Errors
///
/// Fails as [`plan_model`] does, and with [`PolarsError::Port`] when an input or `output`
/// fails.
pub fn execute_model(
    python: &dyn Python,
    files: &dyn FileSystem,
    model: &Model,
    inputs: &BTreeMap<String, Box<dyn Input + '_>>,
    output: &mut dyn Output,
    work_dir: &Path,
    cancel: &CancelToken,
) -> Result<(), PolarsError> {
    let schemas = inputs
        .iter()
        .map(|(name, input)| (name.clone(), input.schema()))
        .collect();
    let place = Place {
        python,
        files,
        work_dir,
        cancel,
    };
    call(&place, model, "execute", &schemas, inputs, output).map(|_| ())
}

/// The output of a plan: the schema alone.
#[derive(Default)]
struct Schemas(Option<SchemaRef>);

impl Output for Schemas {
    fn start(&mut self, schema: &SchemaRef) -> Result<(), PortError> {
        self.0 = Some(schema.clone());
        Ok(())
    }

    fn write(&mut self, _batch: &RecordBatch) -> Result<(), PortError> {
        Ok(())
    }
}

/// What a child needs besides its model.
struct Place<'a> {
    python: &'a dyn Python,
    files: &'a dyn FileSystem,
    work_dir: &'a Path,
    cancel: &'a CancelToken,
}

/// Runs the child of `model` in its directory, which exists only meanwhile, and returns the
/// columns of its report.
fn call(
    place: &Place<'_>,
    model: &Model,
    mode: &str,
    schemas: &BTreeMap<String, SchemaRef>,
    inputs: &BTreeMap<String, Box<dyn Input + '_>>,
    output: &mut dyn Output,
) -> Result<BTreeMap<String, Vec<String>>, PolarsError> {
    let dir = model_dir(place.work_dir, &model.name)?;
    if place.cancel.is_cancelled() {
        return Err(PolarsError::Cancelled);
    }
    let result = prepare(place.files, &dir, model)
        .and_then(|()| speak(place, &dir, model, mode, schemas, inputs, output));
    // The error of the child says more than that of its directory.
    let removed = match place.files.exists(&dir) {
        Ok(true) => place.files.remove_dir_all(&dir),
        Ok(false) => Ok(()),
        Err(error) => Err(error),
    };
    let columns = result?;
    removed?;
    Ok(columns)
}

/// Starts the child of `model` in `dir`, speaks with it to its end and reads its report.
fn speak(
    place: &Place<'_>,
    dir: &Path,
    model: &Model,
    mode: &str,
    schemas: &BTreeMap<String, SchemaRef>,
    inputs: &BTreeMap<String, Box<dyn Input + '_>>,
    output: &mut dyn Output,
) -> Result<BTreeMap<String, Vec<String>>, PolarsError> {
    let conversation = Conversation {
        script: CHILD,
        current_dir: dir,
        cancel: place.cancel,
    };
    let mut said = None;
    let ended = place.python.converse(&conversation, &mut |from, to| {
        let mut exchange = Exchange::new(model, inputs, &mut *output);
        let stop = match exchange.run(mode, schemas, from, to) {
            Ok(report) => {
                said = Some(Ok(report));
                return Ok(());
            }
            Err(stop) => stop,
        };
        match stop {
            Stop::Ended => Ok(()),
            Stop::Failed(error) => {
                said = Some(Err(error));
                // The port kills the child; `said` has the error to report.
                Err(PortError::Failed(message!(
                    "engine-polars-exchange-stopped"
                )))
            }
        }
    });
    let ended = match (ended, said) {
        (Err(PortError::Cancelled), _) => return Err(PolarsError::Cancelled),
        (_, Some(Err(error))) => return Err(error),
        (Err(error), _) => return Err(error.into()),
        (Ok(ended), Some(Ok(report))) => return outcome(model, report, &ended),
        (Ok(ended), None) => ended,
    };
    Err(stopped(model, &ended))
}

/// Turns the child's report into the result of the call.
fn outcome(
    model: &Model,
    report: Report,
    ended: &ProcessOutput,
) -> Result<BTreeMap<String, Vec<String>>, PolarsError> {
    let failed = |step, failure| {
        Err(PolarsError::StepFailed {
            model: model.name.clone(),
            step,
            failure,
        })
    };
    match report {
        Report::Ok { columns } if ended.code == Some(0) => Ok(columns),
        Report::Ok { .. } => Err(stopped(model, ended)),
        Report::NoPolars(raised) => Err(PolarsError::PolarsMissing {
            model: model.name.clone(),
            step: raised.step,
            kind: raised.kind,
            message: raised.message,
        }),
        Report::LoadFailed(raised) => Err(PolarsError::LoadFailed {
            model: model.name.clone(),
            file: model.module.display().to_string(),
            kind: raised.kind,
            message: raised.message,
        }),
        Report::NotLazyFrame(raised) => failed(
            raised.step,
            StepFailure::NotLazyFrame {
                returned: raised.message,
            },
        ),
        Report::Exception(raised) => failed(
            raised.step,
            StepFailure::Exception {
                kind: raised.kind,
                message: raised.message,
            },
        ),
    }
}

/// The error of a child that stopped without a report.
fn stopped(model: &Model, ended: &ProcessOutput) -> PolarsError {
    let code = ended.code.map_or_else(
        || text!("engine-polars-a-signal"),
        |code| text!("engine-polars-exit-code", code),
    );
    let stderr = String::from_utf8_lossy(&ended.stderr);
    misspoken(
        model,
        text!("engine-polars-stopped", code, code2 = stderr.trim()),
    )
}

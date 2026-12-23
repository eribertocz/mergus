//! Tests of the `subprocess` level, with the real, confined Python child and `polars`
//! (MG-REQ-0619, MG-REQ-0679, MG-REQ-0688). They skip when no interpreter with `polars` is found
//! and `CI` is unset; in CI they fail instead.

mod contract;
mod damaged;
mod isolation;
mod loading;
mod parameters;
mod plain;
mod planning;
mod streaming;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use arrow::array::{Array, Float64Array, RecordBatch};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use arrow::ipc::reader::FileReader;
use mergus_engine_polars::{
    Input, Model, Output, Parameter, Planned, PolarsError, Rows, Source, Step, child_environment,
    execute_model, plan_model,
};
use mergus_ports::real::{RealEnvironment, RealFileSystem, RealPython, RealRandom};
use mergus_ports::{CancelToken, Entry, Environment, FileSystem, PortError, Python, Random};

/// A new, empty directory for the test `name`, under the target directory of the tests.
#[cfg(test)]
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-polars-{name}-{:016x}",
        RealRandom::new().next_u64()
    ));
    RealFileSystem.create_dir_all(&dir).unwrap();
    dir
}

/// Writes `contents` at `path`, creating its parents.
#[cfg(test)]
fn write(path: &Path, contents: &str) {
    RealFileSystem
        .create_dir_all(path.parent().unwrap())
        .unwrap();
    RealFileSystem.write(path, contents.as_bytes()).unwrap();
}

/// The interpreter of a project at `root`, with the child environment of a run whose work
/// directory is `work_dir` and the variables of `environment`. `None` when it has no
/// `polars` and `CI` is unset.
#[cfg(test)]
fn python_with(root: &Path, work_dir: &Path, environment: &dyn Environment) -> Option<RealPython> {
    let env = child_environment(&work_dir.display().to_string(), environment);
    let found = RealPython::locate(None, root, env);
    let ci = RealEnvironment.var("CI").is_some();
    let python = match found {
        Ok(python) => python,
        Err(_) if !ci => return None,
        Err(error) => panic!("no Python interpreter in CI: {error}"),
    };
    let check = python
        .run("import site\nsite.main()\nimport polars\n", &[], root)
        .unwrap();
    match check.code {
        Some(0) => {
            mergus_sim::allow_confined(&python, root).unwrap();
            Some(python)
        }
        _ if !ci => None,
        _ => panic!(
            "the Python of CI cannot import polars: {}",
            String::from_utf8_lossy(&check.stderr)
        ),
    }
}

/// [`python_with`] the environment of this process.
#[cfg(test)]
fn python(root: &Path, work_dir: &Path) -> Option<RealPython> {
    python_with(root, work_dir, &RealEnvironment)
}

/// The model `name` in the file `models/<file>.py` of `root`, made of one step, `step`, whose
/// parameter `joined` reads the input `joined`.
#[cfg(test)]
fn model(root: &Path, name: &str, file: &str, step: &str) -> Model {
    Model {
        name: name.to_owned(),
        module: root.join("models").join(format!("{file}.py")),
        lib: root.join("lib"),
        steps: vec![reads(step, "joined", Source::Input("joined".to_owned()))],
    }
}

/// The step `name`, whose only parameter, `parameter`, reads `source`.
#[cfg(test)]
fn reads(name: &str, parameter: &str, source: Source) -> Step {
    Step {
        name: name.to_owned(),
        parameters: vec![Parameter {
            name: parameter.to_owned(),
            source,
        }],
    }
}

/// The real file system, except that a directory it is told to delete is moved to `kept`, where
/// a test reads what its child left, as `0`, `1`…
struct Kept {
    kept: PathBuf,
    count: AtomicUsize,
}

#[cfg(test)]
impl Kept {
    fn new(root: &Path) -> Self {
        let kept = root.join("kept");
        RealFileSystem.create_dir_all(&kept).unwrap();
        Self {
            kept,
            count: AtomicUsize::new(0),
        }
    }

    /// The directory of the last child that ended.
    fn last(&self) -> PathBuf {
        let count = self.count.load(Ordering::SeqCst);
        self.kept.join((count - 1).to_string())
    }
}

impl FileSystem for Kept {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        RealFileSystem.read(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        RealFileSystem.write(path, contents)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        RealFileSystem.remove_file(path)
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        let count = self.count.fetch_add(1, Ordering::SeqCst);
        RealFileSystem.rename_dir(path, &self.kept.join(count.to_string()))
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        RealFileSystem.create_dir_all(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        RealFileSystem.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        RealFileSystem.exists(path)
    }

    fn canonicalize(&self, path: &Path) -> Result<PathBuf, PortError> {
        RealFileSystem.canonicalize(path)
    }

    fn entry(&self, path: &Path) -> Result<Entry, PortError> {
        RealFileSystem.entry(path)
    }
}

/// An input in memory, which notes the columns of each reading.
struct Table {
    schema: SchemaRef,
    batches: Vec<RecordBatch>,
    readings: Mutex<Vec<Vec<usize>>>,
}

impl Input for Table {
    fn schema(&self) -> SchemaRef {
        self.schema.clone()
    }

    fn read(&self, columns: &[usize]) -> Result<Rows<'_>, PortError> {
        let mut readings = self
            .readings
            .lock()
            .map_err(|error| PortError::Failed(error.to_string()))?;
        readings.push(columns.to_vec());
        let columns = columns.to_vec();
        Ok(Box::new(self.batches.iter().map(move |batch| {
            batch
                .project(&columns)
                .map_err(|error| PortError::Failed(error.to_string()))
        })))
    }
}

impl Input for &Table {
    fn schema(&self) -> SchemaRef {
        (**self).schema()
    }

    fn read(&self, columns: &[usize]) -> Result<Rows<'_>, PortError> {
        (**self).read(columns)
    }
}

#[cfg(test)]
impl Table {
    fn new(schema: SchemaRef, batches: Vec<RecordBatch>) -> Self {
        Self {
            schema,
            batches,
            readings: Mutex::new(Vec::new()),
        }
    }

    /// `amount` and `rate`, of two rows.
    fn joined() -> Self {
        let schema = floats(&["amount", "rate"]);
        let rows = batch(&schema, &[&[10.0, 2.0], &[2.0, 0.5]]);
        Self::new(schema, vec![rows])
    }

    /// The columns of each reading so far.
    fn readings(&self) -> Vec<Vec<usize>> {
        self.readings.lock().unwrap().clone()
    }
}

/// A result in memory.
#[derive(Debug, Default)]
struct Collected {
    schema: Option<SchemaRef>,
    batches: Vec<RecordBatch>,
}

impl Output for Collected {
    fn start(&mut self, schema: &SchemaRef) -> Result<(), PortError> {
        if self.schema.is_some() {
            return Err(PortError::Failed("the result started twice".to_owned()));
        }
        self.schema = Some(schema.clone());
        Ok(())
    }

    fn write(&mut self, batch: &RecordBatch) -> Result<(), PortError> {
        self.batches.push(batch.clone());
        Ok(())
    }
}

/// A schema of nullable `Float64` columns.
#[cfg(test)]
fn floats(names: &[&str]) -> SchemaRef {
    Arc::new(Schema::new(
        names
            .iter()
            .map(|name| Field::new(*name, DataType::Float64, true))
            .collect::<Vec<_>>(),
    ))
}

/// A batch of `schema` with one `Float64` column per slice.
#[cfg(test)]
fn batch(schema: &SchemaRef, columns: &[&[f64]]) -> RecordBatch {
    let arrays: Vec<Arc<dyn Array>> = columns
        .iter()
        .map(|values| Arc::new(Float64Array::from(values.to_vec())) as Arc<dyn Array>)
        .collect();
    RecordBatch::try_new(schema.clone(), arrays).unwrap()
}

/// The values of the `Float64` column `name` of `batches`.
#[cfg(test)]
fn column(batches: &[RecordBatch], name: &str) -> Vec<f64> {
    batches
        .iter()
        .flat_map(|batch| {
            let array = batch.column_by_name(name).unwrap();
            let floats = array.as_any().downcast_ref::<Float64Array>().unwrap();
            floats.values().to_vec()
        })
        .collect()
}

/// The batches of the Arrow IPC file at `path`.
#[cfg(test)]
fn read_ipc(path: &Path) -> Vec<RecordBatch> {
    let reader = FileReader::try_new(RealFileSystem.open(path).unwrap(), None).unwrap();
    reader.map(Result::unwrap).collect()
}

/// The text of the file at `path`.
#[cfg(test)]
fn read(path: &Path) -> String {
    String::from_utf8(RealFileSystem.read(path).unwrap()).unwrap()
}

/// Runs `script` in `dir` and fails the test when it fails.
#[cfg(test)]
fn run_script(python: &RealPython, script: &str, dir: &Path) {
    let output = python.run(script, &[], dir).unwrap();
    let mut stderr = std::io::stderr();
    stderr.write_all(&output.stderr).unwrap();
    assert_eq!(output.code, Some(0), "the script failed");
}

/// Plans `model` with a cancel token that is never set. Its input `joined` has the columns
/// `amount` and `rate`.
#[cfg(test)]
fn plan(
    python: &dyn Python,
    files: &dyn FileSystem,
    model: &Model,
    work_dir: &Path,
) -> Result<Planned, PolarsError> {
    let inputs = BTreeMap::from([("joined".to_owned(), floats(&["amount", "rate"]))]);
    plan_model(python, files, model, &inputs, work_dir, &CancelToken::new())
}

/// Executes `model` on `inputs` with a cancel token that is never set.
#[cfg(test)]
fn execute(
    python: &dyn Python,
    files: &dyn FileSystem,
    model: &Model,
    inputs: &[(&str, &Table)],
    work_dir: &Path,
) -> Result<Collected, PolarsError> {
    let inputs = inputs
        .iter()
        .map(|(name, table)| ((*name).to_owned(), Box::new(*table) as Box<dyn Input + '_>))
        .collect();
    let mut output = Collected::default();
    let cancel = CancelToken::new();
    execute_model(
        python,
        files,
        model,
        &inputs,
        &mut output,
        work_dir,
        &cancel,
    )?;
    Ok(output)
}

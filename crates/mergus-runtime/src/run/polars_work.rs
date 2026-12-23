//! The work of a `.py` model whose steps Polars runs, through `mergus-engine-polars`: one child
//! process per model, in its own fresh directory under the model's scratch directory, at the
//! `subprocess` level, with the allowlisted environment the interpreter was located with
//! (MG-REQ-0679, MG-REQ-0688). Its inputs are read from the result files of the models before
//! it, or, for raw, a seed or a table read in place, streamed out of a DuckDB session of their
//! own ([`super::raw_rows`]), and its result is written under its stored names (MG-REQ-0639), a batch at a time.

use std::collections::BTreeMap;
use std::path::Path;

use arrow::datatypes::SchemaRef;
use mergus_engine_polars::PolarsError;
use mergus_engine_polars::{Input, execute_model, plan_model};
/// A `.py` model of Polars steps, and what they read.
pub use mergus_engine_polars::{
    Model as PolarsModel, Parameter as PolarsParameter, Source as PolarsSource, Step as PolarsStep,
};
use mergus_ports::{CancelToken, FileSystem, Python};

use super::raw_rows::{Failed, RawRows};
use super::result_file::{ResultFile, StoredResult};
use super::{ModelWork, SqlWork, StepContext, StepFailure};

/// A `.py` model of Polars steps, run by [`execute_model`] in one child.
pub struct PolarsWork<'a> {
    /// The interpreter, located once per run with the allowlisted environment.
    pub python: &'a dyn Python,
    /// The file system of the model's files.
    pub files: &'a dyn FileSystem,
    /// The model.
    pub model: PolarsModel,
    /// The schema of each input it reads, by name: a model, or a table of [`Self::raw`].
    pub schemas: BTreeMap<String, SchemaRef>,
    /// The segment that reads each raw table, seed or table read in place among its inputs,
    /// by name: DuckDB alone reads the stores (MG-REQ-0679). None of its rows is written to
    /// a file: they stream to the child as it asks for them.
    pub raw: BTreeMap<String, SqlWork<'a>>,
}

impl PolarsWork<'_> {
    /// The name of the step whose result is that of the model.
    #[must_use]
    pub fn result(&self) -> &str {
        let last = self.model.steps.last();
        last.map_or(&self.model.name, |step| &step.name)
    }

    /// Plans the model against the schemas of its inputs, in a fresh directory under
    /// `work_dir`, and returns the schema of the result (MG-REQ-0679.2). Planning comes before
    /// stage 5, which alone checks the run's token (MG-REQ-0708.1): it is not cancelled.
    ///
    /// # Errors
    ///
    /// Fails with the [`StepFailure`] of the engine.
    pub fn describe(&self, work_dir: &Path) -> Result<SchemaRef, StepFailure> {
        plan_model(
            self.python,
            self.files,
            &self.model,
            &self.schemas,
            work_dir,
            &CancelToken::new(),
        )
        .map(|planned| planned.schema)
        .map_err(|error| self.failure(&error))
    }

    fn failure(&self, error: &PolarsError) -> StepFailure {
        StepFailure {
            name: self.model.name.clone(),
            code: error.code(),
            message: error.to_string(),
        }
    }

    fn internal(&self, message: &str) -> StepFailure {
        StepFailure {
            name: self.model.name.clone(),
            code: None,
            message: format!("internal error: {message}"),
        }
    }

    /// The result file of each model it reads, from `context`, and the rows of each raw table,
    /// which say in `failed` why they cannot be read.
    fn inputs<'c>(
        &'c self,
        context: &'c StepContext<'_>,
        failed: &'c Failed,
    ) -> Result<BTreeMap<String, Box<dyn Input + 'c>>, StepFailure> {
        let mut inputs: BTreeMap<String, Box<dyn Input + 'c>> = BTreeMap::new();
        for (name, planned) in &self.schemas {
            if let Some(work) = self.raw.get(name) {
                let rows = RawRows::new(name, work, context, failed)?;
                inputs.insert(name.clone(), Box::new(rows));
                continue;
            }
            let path = context
                .inputs
                .get(name)
                .ok_or_else(|| self.internal(&format!("no result for `{name}`")))?;
            let input =
                ResultFile::new(self.files, path).map_err(|error| self.failure(&error.into()))?;
            let input = input.planned_as(planned);
            inputs.insert(name.clone(), Box::new(input));
        }
        Ok(inputs)
    }
}

impl ModelWork for PolarsWork<'_> {
    fn run(&self, context: &StepContext<'_>) -> Result<(), StepFailure> {
        let failed = Failed::default();
        let inputs = self.inputs(context, &failed)?;
        let mut output = StoredResult {
            files: self.files,
            path: context.output,
            writer: None,
        };
        execute_model(
            self.python,
            self.files,
            &self.model,
            &inputs,
            &mut output,
            context.scratch,
            context.cancel,
        )
        .map_err(|error| failed.take().unwrap_or_else(|| self.failure(&error)))?;
        output.finish().map_err(|error| self.failure(&error.into()))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use arrow::datatypes::Schema;
    use mergus_ports::{CancelToken, FileSystem, PortError};
    use mergus_sim::{SimFileSystem, SimPython};

    use super::{Failed, PolarsModel, PolarsWork, ResultFile, StepContext};

    /// MG-REQ-0153.4: an input that cannot be read keeps its kind and names its file.
    #[test]
    fn mg_req_0153_an_input_that_is_missing_or_damaged_keeps_its_kind() {
        let files = SimFileSystem::new();
        let path = PathBuf::from("/stg.arrow");
        let work = PolarsWork {
            python: &SimPython::new(),
            files: &files,
            model: PolarsModel {
                name: "orders".to_owned(),
                module: PathBuf::from("/orders.py"),
                lib: PathBuf::from("/lib"),
                steps: Vec::new(),
            },
            schemas: BTreeMap::from([("stg".to_owned(), Arc::new(Schema::empty()))]),
            raw: BTreeMap::new(),
        };
        let failure = |inputs: &BTreeMap<String, PathBuf>| {
            let context = StepContext {
                model: "orders",
                inputs,
                output: Path::new("/result.arrow"),
                scratch: Path::new("/scratch"),
                cancel: &CancelToken::new(),
                raw_snapshot: None,
            };
            work.inputs(&context, &Failed::default()).err().unwrap()
        };
        assert_eq!(failure(&BTreeMap::new()).code, None);
        let inputs = BTreeMap::from([("stg".to_owned(), path.clone())]);
        let missing = failure(&inputs);
        assert_eq!(missing.code, Some("MG-0108"));
        assert!(missing.message.contains("/stg.arrow"), "{missing:?}");
        files.write(&path, b"no rows").unwrap();
        assert_eq!(failure(&inputs).code, Some("MG-0109"));
        let opened = ResultFile::new(&files, &path).err();
        assert!(matches!(opened, Some(PortError::Undecodable(_))));
    }
}

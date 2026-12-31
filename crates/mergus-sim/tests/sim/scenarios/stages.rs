//! The stages of one run of the project of [`crate::scenarios::failures`], each of which can be made
//! to fail: stage 1 reads it, stages 2 and 3 plan it, stage 4 clears it, stage 5 computes
//! the candidates with works that write their rows, and the rows of each candidate.

use mergus_contracts::Text;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use arrow::array::{Int64Array, RecordBatch};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::ipc::reader::FileReader;
use arrow::ipc::writer::FileWriter;
use mergus_cycle::{
    COMPLETE, ModelWork, ReadPorts, Run, StepContext, Work, plan_project, read_project,
};
use mergus_plan::{
    Cleared, Gate, GateCheck, GateError, GateInput, Plan, PlanRequest, StepFailure, evaluate,
};
use mergus_ports::real::RealSqlParser;
use mergus_ports::{CancelToken, FileSystem};
use mergus_project::ReadProject;
use mergus_publish::{CANDIDATES, RESULT};
use mergus_sim::SimFileSystem;

use crate::scenarios::world::World;

/// The project root.
pub const ROOT: &str = "/p";
/// The models, in name order, the order of the gold tables.
pub const MODELS: [&str; 3] = [
    "gold.sales.orders_big",
    "gold.sales.orders_count",
    "gold.sales.stg_orders",
];

/// The parser of every run: its DuckDB opens once per process, not once per seed.
static PARSER: OnceLock<RealSqlParser> = OnceLock::new();

pub fn at(relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(PathBuf::from(ROOT), |path, part| path.join(part))
}

/// Every file under `dir` with its bytes, sorted.
pub fn tree(files: &dyn FileSystem, dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in files.list_dir(dir).unwrap_or_default() {
        match files.read(&entry) {
            Ok(bytes) => found.push((entry, bytes)),
            Err(_) => found.extend(tree(files, &entry)),
        }
    }
    found.sort();
    found
}

/// The fingerprints of the complete candidates.
pub fn candidates(files: &dyn FileSystem) -> BTreeSet<String> {
    let dir = at(CANDIDATES);
    files
        .list_dir(&dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|candidate| files.exists(&candidate.join(COMPLETE)).unwrap_or(false))
        .filter_map(|candidate| Some(candidate.file_name()?.to_string_lossy().into_owned()))
        .collect()
}

/// Stage 1, with a model that does not parse when `broken`.
pub fn read(world: &World, broken: bool) -> Option<ReadProject> {
    let broken_model = at("code/models/broken.sql");
    if broken {
        world
            .files
            .write(&broken_model, b"SELEC FROM WHERE")
            .unwrap();
    }
    let ports = ReadPorts {
        files: &*world.files,
        parser: PARSER.get_or_init(RealSqlParser::new),
        python: None,
        database: None,
    };
    let read = read_project(&ports, Path::new(ROOT)).ok();
    if broken {
        world.files.remove_file(&broken_model).unwrap();
    }
    read
}

/// Stages 2 and 3; the selection names a model that does not exist when `unknown`.
pub fn plan(world: &World, project: &ReadProject, unknown: bool) -> Option<Plan> {
    let mut names: BTreeSet<String> = MODELS.iter().map(|name| (*name).to_owned()).collect();
    if unknown {
        names.insert("nowhere".to_owned());
    }
    let mut request = PlanRequest::new("0.5.0", "dev", names);
    request.max_parallel = 1.try_into().unwrap();
    plan_project(project, &request, &candidates(&*world.files)).ok()
}

/// Stage 4: every gate waits for a later phase, but one blocks when `blocked`.
pub fn gate(blocked: bool) -> Option<Cleared> {
    let checks = Gate::ALL
        .into_iter()
        .filter(|gate| *gate != Gate::Credentials)
        .map(|gate| {
            let check = if blocked && gate == Gate::SqlSafety {
                GateCheck::Checked(vec![GateError {
                    gate,
                    code: "MG-0308",
                    model: Some("gold.sales.stg_orders".to_owned()),
                    step: None,
                    message: Text::verbatim("the step writes"),
                    fix: Text::verbatim("remove the write"),
                }])
            } else {
                GateCheck::NotApplicable {
                    phase: "9.0".to_owned(),
                }
            };
            (gate, check)
        })
        .collect();
    let input = GateInput {
        checks,
        required: Vec::new(),
        existence: BTreeMap::new(),
    };
    evaluate(&input).unwrap().clear().ok()
}

/// A work that writes `rows` as its result, or fails when `fails`.
struct Rows {
    files: Arc<SimFileSystem>,
    rows: Vec<i64>,
    fails: bool,
}

impl ModelWork for Rows {
    fn run(&self, context: &StepContext<'_>) -> Result<(), StepFailure> {
        let failure = |message: String| StepFailure {
            rule: None,
            name: context.model.to_owned(),
            code: Some("MG-0101"),
            message: Text::verbatim(message),
        };
        if self.fails {
            return Err(failure("the step failed".to_owned()));
        }
        write_rows(&*self.files, context.output, &self.rows).map_err(failure)
    }
}

fn write_rows(files: &dyn FileSystem, path: &Path, rows: &[i64]) -> Result<(), String> {
    let schema = Arc::new(Schema::new(vec![Field::new("n", DataType::Int64, false)]));
    let column = Arc::new(Int64Array::from(rows.to_vec()));
    let batch =
        RecordBatch::try_new(Arc::clone(&schema), vec![column]).map_err(|e| e.to_string())?;
    let target = files.create(path).map_err(|e| e.to_string())?;
    let mut writer = FileWriter::try_new(target, &schema).map_err(|e| e.to_string())?;
    writer.write(&batch).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())
}

/// Stage 5 of the run `run_id`: the works write rows drawn from `value`; the model
/// `failing` fails. Returns the error of the run.
pub fn execute(
    world: &World,
    plan: &Plan,
    cleared: &Cleared,
    value: i64,
    failing: Option<&str>,
    run_id: &str,
) -> Result<(), String> {
    let files: &dyn FileSystem = &*world.files;
    let run = Run::begin(files, Path::new(ROOT), run_id, CancelToken::new())
        .map_err(|error| error.to_string())?;
    let adopted = run.adopt(plan).map_err(|error| error.to_string())?;
    let models: BTreeMap<String, Box<dyn ModelWork>> = MODELS
        .iter()
        .zip(1..)
        .map(|(model, offset)| {
            let work: Box<dyn ModelWork> = Box::new(Rows {
                files: Arc::clone(&world.files),
                rows: vec![value * 10 + offset, value],
                fails: failing == Some(*model),
            });
            ((*model).to_owned(), work)
        })
        .collect();
    let mut work = Work {
        extractions: Vec::new(),
        raw_snapshot: None,
        models,
        bytes_scanned: None,
    };
    let executed = run.execute(&adopted, cleared, &mut work);
    run.finish(executed)
        .outcome
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// The fingerprint of `model` in `plan`.
pub fn fingerprint(plan: &Plan, model: &str) -> Option<String> {
    let steps = &plan.document().steps;
    let step = steps.iter().find(|step| step.model == model)?;
    Some(step.fingerprint.clone())
}

/// The rows of the candidate of `model` in `plan`.
pub fn candidate_rows(
    files: &dyn FileSystem,
    plan: &Plan,
    model: &str,
) -> Result<Vec<i64>, String> {
    let fingerprint = fingerprint(plan, model).ok_or("the model is not planned")?;
    let path = at(CANDIDATES).join(fingerprint).join(RESULT);
    let file = files.open(&path).map_err(|error| error.to_string())?;
    let reader = FileReader::try_new(file, None).map_err(|error| error.to_string())?;
    let mut rows = Vec::new();
    for batch in reader {
        let batch = batch.map_err(|error| error.to_string())?;
        let values = batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .ok_or("not a BIGINT column")?;
        rows.extend(values.iter().flatten());
    }
    Ok(rows)
}

//! The tests of the results stage 6 does not test, which stage 5 runs as soon as each is
//! computed (MG-REQ-0803.3), and the models the tests of a run name (MG-REQ-0803.4).

use mergus_contracts::{Text, Told, text};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter_ducklake::resolve_location;
use mergus_catalog::CatalogStore;
use mergus_contracts::generated::mergus_plan_v1::{Step, StepAction};
use mergus_plan::{Plan, StepFailure, Storage};
use mergus_ports::{Database, DatabaseLocation, FileSystem, PortError, SessionLock, SqlParser};
use mergus_project::ReadProject;
use mergus_quality::{Action, CheckEntry, Gate, Relation, Scope, named_models};
use mergus_security::PiiKey;

use super::candidate;
use super::outputs::{self, Outputs};
use super::quality::{checks, key, load_named, named, options};
use super::record::{MonitorHistory, QualityRecord, QualityRecorder};
use super::{INTERNAL, PublishTarget, failure};
use crate::publish::blocked;
use crate::{
    GOLD_STORAGE, Previous, ProjectPii, PublishError, ResultRecord, ResultTests, ResultVerdict,
    TableTests, TestedResult,
};

/// Which results a run tests, and where: those stage 6 publishes there, the others in stage 5.
#[derive(Clone, Debug, Default)]
pub struct TestPlan {
    /// The manifest that stays visible when a test blocks.
    visible: Option<String>,
    /// The fingerprint of each table of that manifest that has one, by published name.
    current: BTreeMap<String, String>,
    /// The published name of each gold model, by model.
    published: BTreeMap<String, String>,
    /// The other models the tests of each model name.
    named: BTreeMap<String, BTreeSet<String>>,
    /// Whether the run publishes.
    publishes: bool,
}

impl TestPlan {
    /// The tests of the run of `read` in `environment`, which publishes into `target`; `None`
    /// when it publishes nothing.
    ///
    /// # Errors
    ///
    /// Fails when the current manifest cannot be read.
    pub fn read(
        files: &dyn FileSystem,
        read: &ReadProject,
        target: Option<&PublishTarget>,
        environment: &str,
    ) -> Result<Self, PublishError> {
        let previous = match target {
            Some(target) => {
                let directory = resolve_location(&read.root, &target.gold.location);
                Previous::read(&CatalogStore::local(files, &directory), environment)?
            }
            None => None,
        };
        let manifest = previous.as_ref().map(Previous::manifest);
        let tables = manifest.into_iter().flat_map(|manifest| &manifest.tables);
        let names: BTreeSet<String> = read.models.iter().map(|m| m.options.name.clone()).collect();
        let models = read.models.iter();
        Ok(Self {
            visible: manifest.map(|manifest| manifest.manifest_id.clone()),
            current: tables
                .filter_map(|table| Some((table.name.clone(), table.fingerprint.clone()?)))
                .collect(),
            published: super::tables::published_names(read)
                .into_iter()
                .map(|(model, name)| (model.to_owned(), name))
                .collect(),
            named: models
                .map(|m| (m.options.name.clone(), named_models(&m.options, &names)))
                .collect(),
            publishes: target.is_some(),
        })
    }

    /// The tests of a run that withholds its publication (MG-REQ-1203.5).
    #[must_use]
    pub fn withheld(mut self) -> Self {
        self.publishes = false;
        self
    }

    /// Whether stage 6 publishes the result of the model `model` of `plan`.
    fn in_stage6(&self, plan: &Plan, model: &str) -> bool {
        self.publishes && plan.storage(model) == Some(Storage::Published)
    }

    /// Whether the run tests the result of `step` of `plan`: one it computes, or one stage 6
    /// writes although an earlier run computed it (MG-REQ-0712).
    #[must_use]
    pub fn tests(&self, plan: &Plan, step: &Step) -> bool {
        if step.action == StepAction::Compute {
            return true;
        }
        let current = self.published.get(&step.model);
        let current = current.and_then(|name| self.current.get(name));
        self.in_stage6(plan, &step.model)
            && !plan.reused(&step.model)
            && current != Some(&step.fingerprint)
    }

    /// The other models that the tests of the run of `plan` name (MG-REQ-0803.4).
    #[must_use]
    pub fn named(&self, plan: &Plan) -> BTreeSet<String> {
        let steps = plan.document().steps.iter();
        steps
            .filter(|step| self.tests(plan, step))
            .filter_map(|step| self.named.get(&step.model))
            .flatten()
            .cloned()
            .collect()
    }
}

/// What the tests of the results of stage 5 run through.
pub struct ResultPorts<'a> {
    /// The files of the work zone.
    pub files: &'a dyn FileSystem,
    /// The DuckDB that runs the tests.
    pub database: &'a dyn Database,
    /// The parser of the SQL conditions.
    pub parser: &'a dyn SqlParser,
    /// The clock, whose time is the tests' `run_time`.
    pub clock: &'a dyn mergus_ports::Clock,
    /// The key of the pseudonyms of the sampled `pii` values (MG-REQ-0815.4).
    pub pii_key: Option<PiiKey>,
}

/// The tests of one model.
struct Tested {
    entries: Vec<CheckEntry>,
    key: Vec<String>,
}

/// The tests of the results of a run that stage 6 does not publish.
pub struct StageTests<'a> {
    ports: ResultPorts<'a>,
    models: BTreeMap<String, Tested>,
    /// The computed models whose blocking tests stage 6 runs.
    left: BTreeSet<String>,
    labels: Option<ProjectPii>,
    sample: u32,
    run_time: i64,
    visible: Option<String>,
}

impl<'a> StageTests<'a> {
    /// The tests of the results of `plan`, made of `read`, that `tests` leaves to stage 5.
    ///
    /// # Errors
    ///
    /// Fails, naming the model, when its tests or its PII labels cannot be read.
    pub fn new(
        ports: ResultPorts<'a>,
        read: &ReadProject,
        plan: &Plan,
        tests: &TestPlan,
    ) -> Result<Self, StepFailure> {
        let (mut models, mut left) = (BTreeMap::new(), BTreeSet::new());
        for step in &plan.document().steps {
            let model = &step.model;
            if step.action != StepAction::Compute {
                continue;
            }
            let entries = checks(ports.parser, read, model)
                .map_err(|message| failure(model, INTERNAL, message))?;
            if tests.in_stage6(plan, model) {
                if entries.iter().any(|it| it.check.action == Action::Block) {
                    left.insert(model.clone());
                }
                continue;
            }
            if entries.is_empty() {
                continue;
            }
            let key = options(read, model).map(key).unwrap_or_default();
            models.insert(model.clone(), Tested { entries, key });
        }
        let labels = if models.is_empty() {
            None
        } else {
            Some(labels(ports.parser, read)?)
        };
        let run_time = outputs::run_time(ports.clock);
        Ok(Self {
            ports,
            models,
            left,
            labels,
            sample: outputs::sample(read),
            run_time,
            visible: tests.visible.clone(),
        })
    }

    /// Runs `entries`, tests of `tested` with the key `key`, on a session that holds its rows
    /// and those of the models they name, and is locked before the first query (MG-REQ-0134).
    fn gate(
        &self,
        tested: &TestedResult<'_>,
        (entries, key): (&[CheckEntry], &[String]),
        outputs: &Outputs<'_>,
    ) -> Result<Gate, StepFailure> {
        let failed = |error: PortError| {
            let message = text!("publish-result-not-loaded", error = error.text::<Text, _>());
            failure(tested.model, GOLD_STORAGE, message)
        };
        let whole = self.ports.database;
        let limited = tested.session.and_then(|limit| whole.limited_to(limit));
        let mut connection = limited
            .as_deref()
            .unwrap_or(whole)
            .connect(&DatabaseLocation::InMemory)
            .map_err(failed)?;
        connection.interrupt_on(tested.cancel);
        let rows = candidate::read_file(self.ports.files, tested.rows).map_err(failed)?;
        candidate::load(connection.as_mut(), tested.model, &rows).map_err(failed)?;
        let name = vec![tested.model.to_owned()];
        let mut references = BTreeMap::from([(tested.model.to_owned(), name.clone())]);
        let results = (self.ports.files, tested.named);
        load_named(connection.as_mut(), entries, results, &mut references)
            .map_err(|(_, error)| failed(error))?;
        connection.lock(&SessionLock::default()).map_err(failed)?;
        let tests = TableTests {
            model: tested.model,
            relation: Relation {
                name: &name,
                columns: &rows.columns(),
                references: &references,
            },
            checks: entries,
            scope: Scope::Full,
            key,
            // No manifest has the rows of a result that is not published.
            published_rows: None,
        };
        outputs.tests(connection.as_mut(), &[tests])
    }
}

impl ResultTests for StageTests<'_> {
    fn named(&self, model: &str) -> BTreeSet<String> {
        let entries = self.models.get(model).map(|it| it.entries.as_slice());
        let names = entries.unwrap_or_default().iter().filter_map(named);
        names
            .filter(|name| *name != model)
            .map(str::to_owned)
            .collect()
    }

    fn left(&self, model: &str) -> bool {
        self.left.contains(model)
    }

    fn run(&self, tested: &TestedResult<'_>) -> Result<ResultVerdict, StepFailure> {
        let Some(model) = self.models.get(tested.model) else {
            return Ok(ResultVerdict::default());
        };
        let last = |entry: &&CheckEntry| named(entry).is_some_and(|it| tested.later.contains(it));
        let due: Vec<CheckEntry> = model
            .entries
            .iter()
            .filter(|entry| last(entry) == tested.last)
            .cloned()
            .collect();
        if due.is_empty() {
            return Ok(ResultVerdict::default());
        }
        let kept = Kept::default();
        let outputs = Outputs {
            recorder: &kept,
            labels: self.labels.as_ref(),
            pii_key: self.ports.pii_key.as_ref(),
            sample: self.sample,
            run_time: self.run_time,
        };
        let gate = self.gate(tested, (&due, &model.key), &outputs)?;
        Ok(ResultVerdict {
            records: kept.0.into_inner(),
            blocked: blocked(&gate, self.visible.as_deref()),
        })
    }
}

/// The labels of the project of `read`, before any model is computed: a column no parse names
/// has every label of what its model reads.
fn labels(parser: &dyn SqlParser, read: &ReadProject) -> Result<ProjectPii, StepFailure> {
    let failed = |message: Text| failure("pii", INTERNAL, message);
    ProjectPii::of_read(read, parser, &BTreeMap::new())
        .map_err(|error| failed(error.text()))?
        .map_err(|errors| {
            let first = errors.first().map(Told::text);
            failed(first.unwrap_or_else(|| Text::verbatim("")))
        })
}

/// The recorder that keeps the records of the tests of one result, until the thread of the run
/// reports them.
#[derive(Default)]
struct Kept(RefCell<Vec<ResultRecord>>);

impl QualityRecorder for Kept {
    fn record(&self, record: QualityRecord<'_>) -> Result<(), Text> {
        let kept = match record {
            QualityRecord::Test(result) => ResultRecord::Test(result.clone()),
            QualityRecord::FailingRows { model, test, rows } => ResultRecord::FailingRows {
                model: model.to_owned(),
                test: test.to_owned(),
                rows: rows.to_vec(),
            },
            other => {
                return Err(text!(
                    "publish-not-an-output",
                    output = format!("{other:?}")
                ));
            }
        };
        self.0.borrow_mut().push(kept);
        Ok(())
    }

    fn history(&self, _: &str) -> MonitorHistory {
        MonitorHistory::default()
    }
}

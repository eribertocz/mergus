//! What a publication writes: the results of a run, each opened only when it is written.

use arrow::datatypes::SchemaRef;
use mergus_adapter::{BatchStream, WriteMode};
use mergus_adapter_ducklake::{StoreView, StoredRow};
use mergus_contracts::generated::mergus_manifest_v1::Table;
use mergus_plan::StepFailure;

use super::error::{PublicationStep, PublishError};

/// One gold table of the plan.
pub struct GoldTable<'a> {
    /// The model that computes it, whose level stage 2 gave.
    pub model: String,
    /// Its manifest entry; stage 6 sets its `level`, `data_version`, `data_token` and `pin`.
    pub entry: Table,
    /// The candidate this run computed, and how it is written; `None` when this run did not
    /// compute the table.
    pub write: Option<(WriteMode, Candidate<'a>)>,
}

/// What a publication writes.
pub struct Results<'a> {
    /// The gold tables of the plan.
    pub gold: Vec<GoldTable<'a>>,
    /// The intermediates of the plan that the store does not hold yet (MG-REQ-0531.1).
    pub intermediate: Vec<Intermediate<'a>>,
    /// The views of those, of both kinds, that are computed when they are read (MG-REQ-0640.2).
    pub views: Vec<StoreView>,
}

impl<'a> From<Vec<GoldTable<'a>>> for Results<'a> {
    fn from(gold: Vec<GoldTable<'a>>) -> Self {
        Self {
            gold,
            intermediate: Vec::new(),
            views: Vec::new(),
        }
    }
}

/// One intermediate to store.
pub struct Intermediate<'a> {
    /// Its row of `mergus.stored`, which names its table.
    pub row: StoredRow,
    /// Its rows.
    pub rows: Rows<'a>,
}

/// The rows of an intermediate that a publication stores.
pub enum Rows<'a> {
    /// The run computed them: its table gets them.
    New(Candidate<'a>),
    /// A view computes them for who reads it (MG-REQ-0640.2).
    Computed,
    /// Its table has them already.
    Held,
}

/// The rows of a result, opened only when they are written: a run has as many results as models,
/// and none is held in memory.
pub struct Candidate<'a> {
    /// Their schema.
    schema: SchemaRef,
    /// Opens them.
    open: Box<dyn FnOnce() -> Result<BatchStream, StepFailure> + 'a>,
}

impl<'a> Candidate<'a> {
    /// The rows of `schema` that `open` opens.
    pub fn new(
        schema: SchemaRef,
        open: impl FnOnce() -> Result<BatchStream, StepFailure> + 'a,
    ) -> Self {
        Self {
            schema,
            open: Box::new(open),
        }
    }

    /// Their schema.
    pub(super) fn schema(&self) -> &SchemaRef {
        &self.schema
    }

    /// Opens them.
    pub(crate) fn open(self) -> Result<BatchStream, PublishError> {
        (self.open)().map_err(PublishError::check(PublicationStep::Commit))
    }
}

impl From<BatchStream> for Candidate<'_> {
    fn from(rows: BatchStream) -> Self {
        Self::new(rows.schema(), || Ok(rows))
    }
}

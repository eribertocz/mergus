//! The whole project, as stage 1 of a run gives it (MG-REQ-0701).

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::{
    Configuration, Identifier, KnownTables, Layout, Macros, ModelOptions, ProjectWarning, Seeds,
};

/// One model of the read project.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadModel {
    /// Its effective options.
    pub options: ModelOptions,
    /// Its stable identifier.
    pub identifier: Identifier,
    /// The text of its file.
    pub code: String,
    /// The code its fingerprint and definition hash take: its parsed tree for a
    /// `.sql` model, its text for a `.py` one (MG-REQ-1204.1, MG-REQ-1204.2).
    pub definition_code: String,
    /// The texts of its tests its fingerprint and definition hash take (MG-REQ-0806.8).
    pub tests: Vec<String>,
    /// The tables it reads: a model bare, a raw table as `raw.<table>`.
    pub inputs: Vec<String>,
    /// The parameters it reads, of the project and of the run (MG-REQ-0696).
    pub parameters: Vec<String>,
    /// `macro:<name>` to the hash of each macro of the project it calls, directly or through
    /// other macros (MG-REQ-0644.1).
    pub macros: BTreeMap<String, String>,
}

/// The output of stage 1: the project in canonical form.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadProject {
    /// The project root.
    pub root: PathBuf,
    /// Its layout.
    pub layout: Layout,
    /// `project.toml` and the source files.
    pub configuration: Configuration,
    /// Its models, in walking order.
    pub models: Vec<ReadModel>,
    /// Its macros; empty when `macros/` was not read.
    pub macros: Macros,
    /// Its seeds.
    pub seeds: Seeds,
    /// Whether its `.py` models were read with the project's Python; without, what they
    /// read is unknown.
    pub python_read: bool,
    /// The Python functions its `.py` models and the `lib` modules they import apply to rows,
    /// each once (MG-REQ-0689).
    pub warnings: Vec<ProjectWarning>,
}

impl ReadProject {
    /// What the steps of its models may name, with the values of its configuration.
    #[must_use]
    pub fn known(&self) -> KnownTables {
        let options: Vec<ModelOptions> = self.models.iter().map(|m| m.options.clone()).collect();
        KnownTables::new(&self.layout, &self.configuration)
            .with_options(&options)
            .with_macros(&self.macros)
    }
}

//! How far the lineage of each model can be trusted, and why (MG-REQ-1129). It says where the data
//! comes from, and nothing of whether the code or the data is right.

use std::collections::BTreeMap;

use mergus_contracts::{Text, text};

use crate::{DUCKDB, ReadModel, ReadProject};

/// How far the lineage of a table can be trusted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trust {
    /// Every table it comes from is known, back to raw, and only through SQL.
    Complete,
    /// Some way passes through Python, or some part does not come from raw, for this cause.
    Partial(Text),
    /// Nothing comes from raw, for this cause.
    None(Text),
}

impl Trust {
    /// Why it is not complete; `None` when it is.
    #[must_use]
    pub fn cause(&self) -> Option<&Text> {
        match self {
            Self::Complete => None,
            Self::Partial(cause) | Self::None(cause) => Some(cause),
        }
    }
}

impl ReadProject {
    /// How far the lineage of each model can be trusted, by its name.
    #[must_use]
    pub fn trust(&self) -> BTreeMap<String, Trust> {
        let models = self.models.iter();
        let models: BTreeMap<&str, &ReadModel> = models
            .map(|model| (model.declaration.name.as_str(), model))
            .collect();
        let mut found = BTreeMap::new();
        for model in models.values() {
            // The models that are still to answer, each before those that wait for it: no model
            // waits for itself, because the tables of a project form no circle.
            let mut waiting = vec![*model];
            while let Some(model) = waiting.last() {
                let inputs = model.inputs.iter();
                let inputs = inputs.filter_map(|input| models.get(input.as_str()));
                let unknown = inputs.filter(|it| !found.contains_key(&it.declaration.name));
                let unknown: Vec<&ReadModel> = unknown.copied().collect();
                if unknown.is_empty() {
                    found.insert(model.declaration.name.clone(), trust(model, &found));
                    waiting.pop();
                } else {
                    waiting.extend(unknown);
                }
            }
        }
        found
    }
}

/// How far the lineage of `model` can be trusted, when `known` says it of the models it reads; a
/// table that is not there is of raw.
fn trust(model: &ReadModel, known: &BTreeMap<String, Trust>) -> Trust {
    let declaration = &model.declaration;
    let name = &declaration.name;
    let inputs: Vec<Option<&Trust>> = model.inputs.iter().map(|it| known.get(it)).collect();
    if inputs.iter().all(|it| matches!(it, Some(Trust::None(_)))) {
        let (path, line) = (&declaration.path, declaration.line_of(&["name"]));
        return Trust::None(text!("project-lineage-none", path, line, name));
    }
    if declaration.code_of(DUCKDB).is_none() {
        let (path, line) = (&declaration.path, declaration.line_of(&["code"]));
        return Trust::Partial(text!("project-lineage-python", path, line, name));
    }
    if let Some(line) = model.query.as_ref().and_then(|query| query.made) {
        let path = declaration.code_of(DUCKDB).map(|code| &code.file.path);
        let path = path.unwrap_or(&declaration.path);
        return Trust::Partial(text!("project-lineage-made", path, line, name));
    }
    let cause = inputs.into_iter().flatten().find_map(Trust::cause);
    cause.map_or(Trust::Complete, |cause| Trust::Partial(cause.clone()))
}

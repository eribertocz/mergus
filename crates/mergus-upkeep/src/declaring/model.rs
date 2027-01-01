//! The draft of the declaration of a model in SQL (MG-REQ-0609.1, MG-REQ-0609.2).

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::{Text, Told, text};
use mergus_load::Attach;
use mergus_project::{CodeFile, Declaration};

use super::draft::Draft;
use super::known::SOURCES;
use super::named::{NamedTables, draft_columns, named_tables, tables_called};
use super::told::Drafted;
use super::{Ambiguous, DeclareError, Declared, Declaring, beside, is_raw, same};

/// The schema of the steps in between, which are drafted without being stored.
const INTERMEDIATE: &str = "intermediate";

impl Declaring<'_> {
    /// Adds to `drafted` the declaration of the model `name`, whose code is `file`, or what the one it
    /// has does not say, and that of each loaded table that it reads and that has none
    /// (MG-REQ-0609.4).
    pub(super) fn model(
        &self,
        declared: &Declared,
        (name, file): (&str, &CodeFile),
        chosen: &BTreeMap<String, String>,
        attach: &mut Attach<'_>,
        drafted: &mut Drafted,
    ) -> Result<(), DeclareError> {
        let not_drafted = |why| DeclareError::NotDrafted {
            table: name.to_owned(),
            why,
        };
        if !file.path.ends_with(".sql") {
            return Err(not_drafted(text!("upkeep-draft-python")));
        }
        let named = named_tables(file, &declared.all, self.parser);
        let named = named.map_err(|error| DeclareError::Unreadable(error.text()))?;
        let named = named.map_err(DeclareError::Invalid)?;
        if named.is_shaped_by_data() {
            return Err(not_drafted(text!("upkeep-draft-shaped")));
        }
        let inputs = self.inputs(declared, (name, &named), chosen)?;
        let new = self.undeclared(declared, &inputs, attach, drafted)?;
        let mut tables: BTreeMap<String, &Declaration> = BTreeMap::new();
        for (local, table) in &inputs {
            let own = new.iter().find(|it| same(&it.name, table));
            let Some(declaration) = declared.of(table).or(own) else {
                return Err(not_drafted(text!("upkeep-draft-not-loaded", table)));
            };
            tables.insert(local.clone(), declaration);
        }
        let given = draft_columns(self.database, (file, &named), &tables)?;
        let given = given.map_err(|fault| DeclareError::Invalid(vec![fault]))?;
        let schema = name.split('.').next().unwrap_or_default();
        let mut draft = Draft {
            name: name.to_owned(),
            code: Some(beside(file).to_owned()),
            computed: same(schema, INTERMEDIATE),
            inputs,
            ..Draft::default()
        };
        drafted.left.extend(draft.giving(&given));
        let folder = file.path.rsplit_once('/').map_or("", |(folder, _)| folder);
        let of_model = self.file_of(declared, &draft, folder)?;
        let own = declared.of(name);
        let personal = of_persons(&draft, own, tables.values().copied());
        drafted.left.extend(personal);
        drafted.add(of_model);
        Ok(())
    }

    /// The table of each name that the code of the model `name` reads: that of its declaration, that
    /// of `chosen`, or the one of the project with that name.
    fn inputs(
        &self,
        declared: &Declared,
        (name, named): (&str, &NamedTables),
        chosen: &BTreeMap<String, String>,
    ) -> Result<Vec<(String, String)>, DeclareError> {
        let own = declared.of(name).map_or(&[][..], |it| &it.inputs);
        let known = self.tables(declared);
        let mut inputs = Vec::new();
        for local in named.names() {
            if let Some(input) = own.iter().find(|input| same(&input.local, local)) {
                inputs.push((input.local.clone(), input.table.clone()));
                continue;
            }
            if let Some(table) = chosen.get(local) {
                inputs.push((local.clone(), table.clone()));
                continue;
            }
            let tables = tables_called(local, name, known.iter().cloned());
            let mut tables: Vec<String> = tables.into_iter().collect();
            if tables.len() > 1 {
                return Err(DeclareError::Ambiguous(Ambiguous {
                    model: name.to_owned(),
                    name: local.clone(),
                    tables,
                }));
            }
            let table = tables.pop().ok_or_else(|| DeclareError::NotDrafted {
                table: name.to_owned(),
                why: text!("upkeep-draft-no-table", name = local),
            })?;
            inputs.push((local.clone(), table));
        }
        Ok(inputs)
    }

    /// Drafts the declaration of each loaded table of `inputs` that has none, and returns them.
    fn undeclared(
        &self,
        declared: &Declared,
        inputs: &[(String, String)],
        attach: &mut Attach<'_>,
        drafted: &mut Drafted,
    ) -> Result<Vec<Declaration>, DeclareError> {
        let missing = inputs.iter().map(|(_, table)| table);
        let missing = missing.filter(|table| is_raw(table) && declared.of(table).is_none());
        let missing: BTreeSet<String> = missing.map(|table| table.to_lowercase()).collect();
        let mut declarations = Vec::new();
        for known in self.known(&missing, attach)? {
            let (draft, left) = Draft::loaded(&known);
            let file = self.file_of(declared, &draft, SOURCES)?;
            declarations.extend(draft.declaration(&file.0.path));
            drafted.left.extend(left);
            drafted.add(file);
        }
        Ok(declarations)
    }
}

/// That each column of `draft` with the name of one of `read` that holds data of persons does not
/// say whether it does too, in `own` neither: only a person knows (MG-REQ-0609.6).
fn of_persons<'d>(
    draft: &Draft,
    own: Option<&Declaration>,
    read: impl Iterator<Item = &'d Declaration>,
) -> Vec<Text> {
    let columns = read.flat_map(|it| &it.columns);
    let personal = columns.filter(|column| column.personal_data == Some(true));
    let personal: Vec<&String> = personal.map(|column| &column.name).collect();
    let is_said = |name: &str| {
        let mut columns = own.iter().flat_map(|it| &it.columns);
        columns.any(|it| same(&it.name, name) && it.personal_data.is_some())
    };
    let columns = draft.columns.iter().map(|column| &column.name);
    let columns = columns.filter(|name| personal.iter().any(|it| same(it, name)) && !is_said(name));
    columns
        .map(|column| text!("upkeep-draft-personal", table = &draft.name, column))
        .collect()
}

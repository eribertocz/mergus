//! The views of the store for the models whose rows it does not keep (MG-REQ-0640.2): any program
//! that reads the store computes them, without Mergus.

use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter_ducklake::{DuckLakeSession, StoreView, qualified_table, schema_and_name};
use mergus_plan::Plan;
use mergus_ports::{DatabaseConnection, SqlText, quote_identifier, sql};
use mergus_project::{Declaration, Kept, RAW, ReadModel, ReadProject, declared_result};

/// What the views of a run are made of.
pub(super) struct Views<'v> {
    read: &'v ReadProject,
    plan: &'v Plan,
    session: &'v DuckLakeSession,
    /// The tables that the store holds, or will hold once the run published.
    held: BTreeSet<String>,
}

impl<'v> Views<'v> {
    /// The views of the models of `read`, as `plan` names them, in the store of `session`, which holds
    /// the results `held`.
    pub(super) fn new(
        (read, plan): (&'v ReadProject, &'v Plan),
        session: &'v DuckLakeSession,
        held: BTreeSet<String>,
    ) -> Self {
        Self {
            read,
            plan,
            session,
            held,
        }
    }

    /// The view of each model of the plan that is not stored, by its name, those it reads first. One
    /// that reads what the store does not hold, as the tables that an environment reads from `prod`,
    /// has none.
    pub(super) fn of_plan(mut self) -> BTreeMap<String, StoreView> {
        let kept = self.read.kept();
        let mut found = BTreeMap::new();
        for step in &self.plan.document().steps {
            let name = step.model.as_str();
            if kept.get(name) != Some(&Kept::View) || self.plan.reused(name) {
                continue;
            }
            let mut models = self.read.models.iter();
            let model = models.find(|model| model.options.name == name);
            let table = self.plan.place(name).map(str::to_owned);
            let Some((model, table)) = model.zip(table) else {
                continue;
            };
            if let Some(view) = self.view(model, table) {
                self.held.insert(view.table.clone());
                found.insert(name.to_owned(), view);
            }
        }
        found
    }

    /// The view `table` of `model`, when the store holds what it reads.
    fn view(&self, model: &ReadModel, table: String) -> Option<StoreView> {
        let names = &model.query.as_ref()?.names;
        let mut connection = self.session.connection();
        let (mut reads, mut given) = (BTreeSet::new(), Vec::new());
        for input in &model.declaration.inputs {
            let declaration = self.read.declaration(&input.table)?;
            let place = self.place(declaration)?;
            let columns = self.columns(connection.as_mut(), declaration, &place)?;
            let (schema, name) = schema_and_name(&place);
            // DuckDB takes `Ventas` and `ventas` for one name.
            let written = names.get(&input.local).into_iter().flatten();
            let written: BTreeMap<String, &String> =
                written.map(|name| (name.to_lowercase(), name)).collect();
            given.extend(written.into_values().map(|local| {
                sql!(
                    "{local} AS (SELECT {columns} FROM {schema}.{name})",
                    local = quote_identifier(local),
                    columns = &columns,
                    schema = quote_identifier(schema),
                    name = quote_identifier(name)
                )
            }));
            reads.insert(place);
        }
        let result = declared_result(&model.declaration, &model.code);
        let query = match given.is_empty() {
            true => result,
            false => sql!(
                "WITH {given} {result}",
                given = SqlText::join(given, &sql!(", ")),
                result
            ),
        };
        Some(StoreView {
            table,
            query,
            reads,
        })
    }

    /// The table of the store that has the rows of `declaration`, when it holds them.
    fn place(&self, declaration: &Declaration) -> Option<String> {
        if declaration.external {
            let (_, name) = schema_and_name(&declaration.name);
            return Some(format!("{RAW}.{name}"));
        }
        let place = self.plan.place(&declaration.name)?;
        self.held.contains(place).then(|| place.to_owned())
    }

    /// The columns that `declaration` says, in their types, from the table `place`; `None` when the
    /// store has not that table with all of them.
    fn columns(
        &self,
        connection: &mut dyn DatabaseConnection,
        declaration: &Declaration,
        place: &str,
    ) -> Option<SqlText> {
        if !declaration.external {
            return Some(declaration.own_columns());
        }
        let table = qualified_table(self.session.alias(), place);
        let given = connection.describe(&sql!("SELECT * FROM {table}", table), &[]);
        let given = given.ok()?;
        let given: Vec<&str> = given.iter().map(|it| it.name.as_str()).collect();
        declaration.columns_of(&given)
    }
}

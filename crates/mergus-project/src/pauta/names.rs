//! The names that a declaration refers to, written as they are declared: they are compared in Unicode
//! NFC and in lower case (`vendor/pauta/spec/1-core.md`, section 3; MG-REQ-0608).

use std::collections::BTreeMap;

use super::comparable;
use super::declaration::Declaration;

/// The declared spelling of each name, by what is compared of it.
type Spelling = BTreeMap<String, String>;

/// Writes each table and each column that `declarations` refer to as its declaration does. A name
/// that nobody declares stays as it is, for the rule that refuses it.
pub(super) fn settle(declarations: &mut [Declaration]) {
    let tables = spelling(declarations.iter().map(|it| it.name.as_str()));
    let columns: BTreeMap<String, Spelling> = declarations
        .iter()
        .map(|it| (it.name.clone(), of_columns(it)))
        .collect();
    let none = Spelling::new();
    let of = |table: &str| columns.get(table).unwrap_or(&none);
    for own in declarations {
        let mine = of(&own.name);
        for input in &mut own.inputs {
            written(&tables, [&mut input.table]);
            written(of(&input.table), input.part.iter_mut().flatten());
        }
        written(mine, own.key.iter_mut().flatten());
        if let Some(parts) = &mut own.parts {
            written(mine, &mut parts.by);
        }
        if let Some(history) = &mut own.history {
            written(mine, &mut history.by);
            written(mine, [&mut history.valid_from, &mut history.valid_to]);
        }
        for check in &mut own.checks {
            written(mine, &mut check.columns);
            if let Some((table, columns)) = &mut check.to {
                written(&tables, [&mut *table]);
                written(of(table), columns);
            }
        }
    }
}

/// How the columns of `declaration` are written.
fn of_columns(declaration: &Declaration) -> Spelling {
    spelling(declaration.columns.iter().map(|it| it.name.as_str()))
}

/// How each of `names` is written.
fn spelling<'n>(names: impl Iterator<Item = &'n str>) -> Spelling {
    names
        .map(|name| (comparable(name), name.to_owned()))
        .collect()
}

/// Puts in each of `names` the way in which `spelling` writes it.
fn written<'n>(spelling: &Spelling, names: impl IntoIterator<Item = &'n mut String>) {
    for name in names {
        if let Some(declared) = spelling.get(&comparable(name)) {
            name.clone_from(declared);
        }
    }
}

//! The options of an incremental read, and those its table cannot run with.

use mergus_contracts::{Text, text};
use mergus_project::Source;

use crate::incremental_error::ExtractError;
use crate::options::{DeletePolicy, LoadOptions, load_options};
use crate::schema_change::SourceColumn;
use crate::table::DeclaredTable;
use crate::temporal::Temporal;

/// The load options of `table`; a table read `whole` has no key to compare or to window
/// (MG-REQ-1205.4).
pub(super) fn options_of(source: &Source, table: &DeclaredTable, whole: bool) -> LoadOptions {
    let mut options = load_options(source, table);
    if whole {
        options.delete_window = None;
        if options.deletes == DeletePolicy::Compare {
            options.deletes = DeletePolicy::None;
        }
    }
    options
}

/// Refuses a delete column that is not one of `columns`, those of the source.
pub(super) fn refuse_no_delete_column(
    source: &Source,
    table: &DeclaredTable,
    options: &LoadOptions,
    columns: &[SourceColumn],
) -> Result<(), ExtractError> {
    match &options.deletes {
        DeletePolicy::Column(column) if !columns.iter().any(|known| &known.name == column) => {
            Err(ExtractError::MissingDeleteColumn {
                source_name: source.name.clone(),
                table: table.name.clone(),
                column: column.clone(),
            })
        }
        _ => Ok(()),
    }
}

/// Refuses `compare` on a table without `key`, and `delete_window` on a table whose
/// incremental column is missing or not a `DATE`, `TIMESTAMP` or `TIMESTAMPTZ`
/// (MG-REQ-0415.4).
pub(super) fn refuse_unrunnable(
    source: &Source,
    table: &DeclaredTable,
    options: &LoadOptions,
    columns: &[SourceColumn],
) -> Result<(), ExtractError> {
    let refuse = |option, reason: Text| ExtractError::DeletesNotRunnable {
        source_name: source.name.clone(),
        table: table.name.clone(),
        option,
        reason,
    };
    if options.deletes == DeletePolicy::Compare && table.key.is_empty() {
        return Err(refuse("deletes", text!("source-compare-without-key")));
    }
    if options.delete_window.is_none() {
        return Ok(());
    }
    let temporal = table.incremental.as_ref().and_then(|column| {
        columns
            .iter()
            .find(|known| &known.name == column)
            .and_then(|known| Temporal::of(&known.data_type))
    });
    match temporal {
        Some(_) => Ok(()),
        None => Err(refuse("delete_window", text!("source-window-not-a-date"))),
    }
}

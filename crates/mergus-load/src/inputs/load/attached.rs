//! The sources that a run attached, each once (MG-REQ-0753.2).

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use mergus_plan::StepFailure;
use mergus_project::Source;
use mergus_source::{AttachedSource, SourceCare};

use crate::inputs::loading::Attach;

/// Why each source cannot be attached, with the tables that were told so.
type Refused = BTreeMap<String, (StepFailure, BTreeSet<String>)>;

/// `source`, attached with `care` by `attach` unless it already is among `attached`, for `table`;
/// or why it cannot be, which each table is told once before it is tried again.
pub(super) fn attached<'l, 'a>(
    (attached, refused): (&'l mut BTreeMap<String, AttachedSource>, &mut Refused),
    (source, care): (&Source, &SourceCare),
    (table, attach): (&str, &mut Box<Attach<'a>>),
) -> Result<&'l mut AttachedSource, StepFailure> {
    if let Some((failure, told)) = refused.get_mut(&source.name)
        && told.insert(table.to_owned())
    {
        return Err(StepFailure {
            name: table.to_owned(),
            ..failure.clone()
        });
    }
    refused.remove(&source.name);
    match attached.entry(source.name.clone()) {
        Entry::Occupied(entry) => Ok(entry.into_mut()),
        Entry::Vacant(entry) => match attach(source, care) {
            Ok(found) => Ok(entry.insert(found)),
            Err(failure) => {
                let failure = StepFailure {
                    name: table.to_owned(),
                    ..failure
                };
                let told = BTreeSet::from([table.to_owned()]);
                refused.insert(source.name.clone(), (failure.clone(), told));
                Err(failure)
            }
        },
    }
}

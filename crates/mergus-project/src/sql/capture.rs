//! What the names of a step read once an operation wrote them (MG-REQ-0377.3): a common table
//! expression or an alias of the step may hide a new name, which would then read another table.

use super::refs::Reference;

/// The catalog, the schema and the table of a name, empty when not written.
pub(super) type Parts = [String; 3];

/// Returns the name that does not read what the operation meant, in a step whose references
/// were `before`, each meant to become the name with the parts in `meant`, and are now `after`;
/// none when every one does.
pub(super) fn captured(before: &[(&Reference, Parts)], after: &[Reference]) -> Option<String> {
    let meant = named(
        before
            .iter()
            .map(|(reference, parts)| (*reference, parts.clone())),
    );
    let read = named(after.iter().map(|reference| (reference, parts(reference))));
    let differs = (0..meant.len().max(read.len())).find(|at| meant.get(*at) != read.get(*at))?;
    let [_, _, table] = meant.get(differs).or(read.get(differs))?;
    Some(table.clone())
}

/// The parts of the name of `reference`.
pub(super) fn parts(reference: &Reference) -> Parts {
    [&reference.catalog, &reference.schema, &reference.table].map(|part| part.to_lowercase())
}

/// The table each reference and each qualifier names, in the order of the text.
fn named<'a>(references: impl Iterator<Item = (&'a Reference, Parts)>) -> Vec<Parts> {
    let mut places = Vec::new();
    for (reference, parts) in references {
        let qualifiers = reference.qualifiers.iter().map(|at| (*at, parts.clone()));
        places.extend(qualifiers);
        places.push((reference.at, parts));
    }
    places.sort_unstable();
    places.into_iter().map(|(_, parts)| parts).collect()
}

//! The raw types the columns of the files of a load take (MG-REQ-0456).

use mergus_contracts::text;
use std::collections::BTreeMap;

use mergus_source::{
    FileFormat, FileOptions, FileReadError, SOURCE_SHEET, common_type, lossless, sql_type,
};

use crate::file_error::FileLoadError;
use crate::file_notices::joined;
use crate::file_prepare::{Prepared, VARCHAR};
use crate::file_rows::RawTypes;
use crate::mask::Mask;

/// The raw types of a load: those `held` by raw, followed by the columns raw lacks, each of
/// the type `columns` declares, else the narrowest type every file's type of it widens to,
/// else `VARCHAR` (MG-REQ-0456.1, MG-REQ-0456.2, MG-REQ-0456.4). With held types, a Parquet
/// column whose type does not widen losslessly to its raw type fails (MG-REQ-0456.3).
pub(crate) fn raw_types(
    options: &FileOptions,
    files: &[Prepared],
    held: Option<&RawTypes>,
) -> Result<RawTypes, FileLoadError> {
    let mut types: RawTypes = held.cloned().unwrap_or_default();
    if let Some(held) = held {
        incompatible(options, files, held)?;
    }
    let (order, mut found) = inferred(files, &types);
    for raw in order {
        let inferred = found.remove(&raw).flatten();
        let data_type = options
            .columns
            .get(&raw)
            .cloned()
            .or(inferred)
            .unwrap_or_else(|| VARCHAR.to_owned());
        types.push((raw, data_type));
    }
    for (raw, data_type) in &mut types {
        if let Some(declared) = options.columns.get(raw) {
            data_type.clone_from(declared);
        }
        // MG-REQ-1031.3: a pseudonym is a `VARCHAR`.
        if files
            .iter()
            .any(|file| file.pseudonymized.iter().any(|(name, _)| name == raw))
        {
            VARCHAR.clone_into(data_type);
        }
        if files.iter().any(|file| file.masked.contains(raw)) {
            *data_type = Mask::raw_type(data_type);
        }
    }
    if options.format == FileFormat::Excel && !types.iter().any(|(raw, _)| raw == SOURCE_SHEET) {
        types.push((SOURCE_SHEET.to_owned(), VARCHAR.to_owned()));
    }
    declared_types(options, files)?;
    Ok(types)
}

/// The type found for each column a load adds: `None` while no file gives one.
type Found = BTreeMap<String, Option<String>>;

/// The columns of `files` that `known` lacks, in the order they are first found, each with
/// the narrowest type every file's type of it casts to, `None` when no file gives one
/// (MG-REQ-0456.2).
fn inferred(files: &[Prepared], known: &RawTypes) -> (Vec<String>, Found) {
    let mut found: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for file in files {
        let hive = file.hive.iter().map(|(raw, _)| (raw, None));
        let columns = file.columns.iter().map(|(column, raw)| (raw, Some(column)));
        for (raw, column) in columns.chain(hive) {
            if known.iter().any(|(name, _)| name == raw) {
                continue;
            }
            if !found.contains_key(raw) {
                order.push(raw.clone());
                found.insert(raw.clone(), None);
            }
            // The type of a column whose cells were told apart is that of them all.
            let counted = file.stats.contains_key(raw);
            let Some(column) = column.filter(|column| column.has_values && !counted) else {
                continue;
            };
            let next = match found.get(raw).cloned().flatten() {
                Some(known) => common_type(&known, &column.data_type),
                None => column.data_type.clone(),
            };
            found.insert(raw.clone(), Some(next));
        }
    }
    for (raw, stats) in joined(files) {
        if stats.is_empty() {
            continue;
        }
        if let Some(found) = found.get_mut(&raw) {
            *found = Some(match found.as_deref() {
                Some(known) => common_type(known, stats.data_type()),
                None => stats.data_type().to_owned(),
            });
        }
    }
    (order, found)
}

/// Fails, naming a file that has the column, when a type `columns` declares cannot be
/// written into SQL (MG-REQ-0007).
fn declared_types(options: &FileOptions, files: &[Prepared]) -> Result<(), FileLoadError> {
    for (raw, data_type) in &options.columns {
        if sql_type(data_type).is_some() {
            continue;
        }
        let file = files
            .iter()
            .find(|file| file.columns.iter().any(|(_, name)| name == raw))
            .map_or_else(String::new, |file| file.planned.file.path.clone());
        return Err(FileReadError::Malformed {
            file,
            message: text!("load-not-a-type", data_type),
        }
        .into());
    }
    Ok(())
}

/// The first Parquet column of `files` whose type does not widen losslessly to the type raw
/// holds (MG-REQ-0456.3); a column of `columns` takes its declared type in every load.
fn incompatible(
    options: &FileOptions,
    files: &[Prepared],
    held: &RawTypes,
) -> Result<(), FileLoadError> {
    if options.format != FileFormat::Parquet {
        return Ok(());
    }
    for file in files {
        for (column, raw) in &file.columns {
            if options.columns.contains_key(raw) {
                continue;
            }
            let Some((_, raw_type)) = held.iter().find(|(name, _)| name == raw) else {
                continue;
            };
            if !lossless(&column.data_type, raw_type) {
                return Err(FileLoadError::Incompatible {
                    file: file.planned.file.path.clone(),
                    column: raw.clone(),
                    raw_type: raw_type.clone(),
                    file_type: column.data_type.clone(),
                });
            }
        }
    }
    Ok(())
}

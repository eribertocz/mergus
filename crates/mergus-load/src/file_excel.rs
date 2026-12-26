//! The Excel files of a load: their columns, named and decided as those of any file, and their
//! rows (MG-REQ-0461 to MG-REQ-0463).

use std::collections::BTreeSet;
use std::path::Path;

use arrow::array::RecordBatch;
use arrow::datatypes::SchemaRef;
use mergus_ports::FileSystem;
use mergus_security::detect_sample;
use mergus_source::{
    Assigned, ExcelField, ExcelFile, ExcelRead, ExcelScan, FileColumn, FileOptions, KnownNames,
    RawNames, SOURCE_SHEET, describe_workbook, read_workbook,
};

use crate::file_error::FileLoadError;
use crate::file_pii::FilePii;
use crate::file_prepare::{Prepared, raws};

/// Whether `text` looks personal: no report shows it (MG-REQ-0406).
pub(crate) fn personal(text: &str) -> bool {
    detect_sample(&[text]).is_some()
}

/// The workbook at `path`, which reports name `relative`.
fn scan<'a>(fs: &'a dyn FileSystem, path: &'a Path, relative: &'a str) -> ExcelScan<'a> {
    ExcelScan {
        fs,
        path,
        relative,
        personal: &personal,
    }
}

/// The names that the raw columns of the table hold and that a file gives: without those of
/// `hive` and that of the sheet; none before the first load.
pub(crate) fn held_names(names: &RawNames, pii: &FilePii<'_>, hive: &[String]) -> Vec<String> {
    let Some(existing) = pii.existing() else {
        return Vec::new();
    };
    names
        .columns()
        .iter()
        .filter(|column| existing.contains(&column.raw) && column.raw != SOURCE_SHEET)
        .filter(|column| !hive.contains(&column.name))
        .map(|column| column.name.clone())
        .collect()
}

/// Describes the workbook `prepared`, and gives its columns their raw names. Returns the
/// raw names of its hive columns `hive`.
pub(crate) fn workbook(
    fs: &dyn FileSystem,
    (options, pii): (&FileOptions, &FilePii<'_>),
    prepared: &mut Prepared,
    hive: &[String],
    names: &mut RawNames,
) -> Result<Vec<Assigned>, FileLoadError> {
    let file = prepared.planned.file.path.clone();
    let held = held_names(names, pii, hive);
    let shared = |found: &[String]| {
        let assigned = names.assign(&file, found, &options.rename);
        assigned.iter().filter(|name| !name.new).count()
    };
    let known = KnownNames {
        names: &held,
        shared: &shared,
    };
    let mut assigned: Vec<Assigned> = Vec::new();
    let mut fields: Vec<ExcelField> = Vec::new();
    let mut keep = |found: &[String]| {
        let every: Vec<String> = found.iter().chain(hive).cloned().collect();
        assigned = names.assign(&file, &every, &options.rename);
        fields = assigned
            .iter()
            .take(found.len())
            .map(|name| field(pii, name))
            .collect();
        fields.clone()
    };
    let scan = scan(fs, &prepared.path, &file);
    let found = describe_workbook(scan, &options.excel, Some(known), &mut keep)?;
    let raws = raws(&assigned);
    pii.check(&file, &raws)?;
    let hive = assigned.split_off(found.names.len());
    // Without rows a file gives no column (MG-REQ-0454.5).
    if found.rows > 0 {
        let read = assigned.into_iter().enumerate();
        for (place, name) in read.filter(|(place, _)| fields[*place].read) {
            keep_column(pii, prepared, (&found, place), &name.column.raw);
            names.keep(name);
        }
    }
    prepared.workbook = Some((found, raws));
    Ok(hive)
}

/// Adds the column at `place` of the workbook `found`, read as `raw`, to those of `prepared`.
fn keep_column(
    pii: &FilePii<'_>,
    prepared: &mut Prepared,
    (found, place): (&ExcelFile, usize),
    raw: &str,
) {
    let raw = raw.to_owned();
    if let Some(form) = pii.pseudonymized(&raw) {
        prepared.pseudonymized.push((raw.clone(), form));
    }
    let stats = &found.stats[place];
    let column = FileColumn {
        name: found.names[place].clone(),
        data_type: stats.data_type().to_owned(),
        has_values: !stats.is_empty(),
    };
    prepared.stats.insert(raw.clone(), stats.clone());
    prepared.columns.push((column, raw));
}

/// What the load decides on the column `name`: a column `pii` blocks, or a new one it flags by
/// name, is not read (MG-REQ-1031, MG-REQ-0406.1).
fn field(pii: &FilePii<'_>, name: &Assigned) -> ExcelField {
    let raw = &name.column.raw;
    let held = pii.blocked(raw) || (name.new && pii.held_by_name(raw));
    ExcelField {
        raw: raw.clone(),
        read: !held,
        shown: !held && !pii.decisions().contains_key(raw),
    }
}

/// The rows of the workbook `file`, its columns in the types of `source`.
pub(crate) fn rows(
    fs: &dyn FileSystem,
    (options, pii): (&FileOptions, &FilePii<'_>),
    file: &Prepared,
    source: &SchemaRef,
) -> Result<Vec<RecordBatch>, FileLoadError> {
    let mut batches = Vec::new();
    let Some((found, raws)) = &file.workbook else {
        return Ok(batches);
    };
    let read: BTreeSet<&String> = file.columns.iter().map(|(_, raw)| raw).collect();
    let reads: Vec<ExcelRead> = raws
        .iter()
        .take(found.names.len())
        .enumerate()
        .filter(|(_, raw)| read.contains(raw))
        .filter_map(|(field, raw)| {
            // A column the detector flagged by its sample is not in `source`.
            let column = source.field_with_name(raw).ok()?;
            Some(ExcelRead {
                raw: raw.clone(),
                field,
                data_type: column.data_type().clone(),
                shown: !pii.decisions().contains_key(raw),
            })
        })
        .collect();
    let scan = scan(fs, &file.path, &file.planned.file.path);
    let mut keep = |batch: RecordBatch| {
        batches.push(batch);
        Ok(())
    };
    read_workbook(scan, &options.excel, (found, &reads), &mut keep)?;
    Ok(batches)
}

//! The numbers and dates of the CSV files of a load, in the forms of `decimal` and `dates`
//! (MG-REQ-0461.4).

use arrow::array::RecordBatch;
use arrow::datatypes::SchemaRef;
use mergus_ports::DatabaseConnection;
use mergus_source::{
    FileColumn, FileFormat, FileOptions, FormedColumn, form_stats, formed_batch, in_forms,
};

use crate::file_error::FileLoadError;
use crate::file_excel::personal;
use crate::file_pii::FilePii;
use crate::file_prepare::Prepared;

/// Finds what the columns of `file` hold that its table reads in its own forms, and gives each
/// its type. A pseudonymized column keeps its text.
pub(crate) fn describe(
    connection: &mut dyn DatabaseConnection,
    (options, pii): (&FileOptions, &FilePii<'_>),
    file: &mut Prepared,
) -> Result<(), FileLoadError> {
    if options.format != FileFormat::Csv || options.csv.forms.is_empty() {
        return Ok(());
    }
    let formed: Vec<usize> = file
        .columns
        .iter()
        .enumerate()
        .filter(|(_, (column, raw))| {
            in_forms(&options.csv.forms, &column.data_type) && pii.pseudonymized(raw).is_none()
        })
        .map(|(place, _)| place)
        .collect();
    let columns: Vec<FileColumn> = formed
        .iter()
        .map(|place| file.columns[*place].0.clone())
        .collect();
    let stats = form_stats(
        connection,
        file.scan(options),
        file.dialect.as_ref(),
        (&file.fields, &columns),
        &personal,
    )?;
    for (place, stats) in formed.into_iter().zip(stats) {
        let (column, raw) = &mut file.columns[place];
        stats.data_type().clone_into(&mut column.data_type);
        let decided = pii.decisions().contains_key(raw);
        let stats = if decided { stats.hidden() } else { stats };
        file.stats.insert(raw.clone(), stats);
    }
    Ok(())
}

/// The rows `batches` of `file`, with the columns read in the forms of the table in the types
/// of `source`.
pub(crate) fn typed(
    (options, pii): (&FileOptions, &FilePii<'_>),
    file: &Prepared,
    batches: Vec<RecordBatch>,
    source: &SchemaRef,
) -> Result<Vec<RecordBatch>, FileLoadError> {
    if file.stats.is_empty() {
        return Ok(batches);
    }
    let columns: Vec<FormedColumn> = file
        .stats
        .keys()
        .filter_map(|raw| {
            let column = source.field_with_name(raw).ok()?;
            Some(FormedColumn {
                raw: raw.clone(),
                data_type: column.data_type().clone(),
                shown: !pii.decisions().contains_key(raw),
            })
        })
        .collect();
    let mut before = 0;
    let mut typed = Vec::new();
    for batch in batches {
        let scan = file.scan(options);
        typed.push(formed_batch(scan, before, &batch, &columns, &personal)?);
        before += batch.num_rows();
    }
    Ok(typed)
}

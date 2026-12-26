//! The numbers and dates of CSV files in the forms of `decimal` and `dates` (MG-REQ-0461.4).

#![cfg(test)]

use std::path::Path;

use arrow::array::{ArrayRef, AsArray, RecordBatch, StringArray};
use arrow::compute::cast;
use arrow::datatypes::DataType;
use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{Database, DatabaseLocation, FileSystem};
use mergus_source::{
    CsvOptions, FileColumn, FileFormat, FileScan, FormedColumn, TextForms, form_stats,
    formed_batch, in_forms, sniff_dialect,
};

fn options() -> CsvOptions {
    CsvOptions {
        delimiter: Some(";".to_owned()),
        header: Some(true),
        encoding: "utf-8".to_owned(),
        forms: TextForms {
            dates: Some("%d/%m/%Y".to_owned()),
            decimal: Some(",".to_owned()),
        },
        ..CsvOptions::default()
    }
}

fn scan<'a>(path: &'a Path, csv: &'a CsvOptions) -> FileScan<'a> {
    FileScan {
        path,
        relative: "ventas.csv",
        format: FileFormat::Csv,
        csv,
        json_array: false,
    }
}

#[test]
fn mg_req_0461_4_the_columns_of_a_csv_file_have_the_types_of_the_forms() {
    let folder = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-forms");
    let path = folder.join("ventas.csv");
    let text = "id;fecha;monto;nota\n1;03/02/2026;1.234,50;5\n2;31/02/2026;7;a@b.co\n3;;-2,5;6\n";
    RealFileSystem.write(&path, text.as_bytes()).unwrap();
    let mut connection = RealDatabase::new(&folder.join("cache"))
        .connect(&DatabaseLocation::InMemory)
        .unwrap();
    let csv = options();
    let dialect = sniff_dialect(connection.as_mut(), scan(&path, &csv)).unwrap();
    let columns: Vec<FileColumn> = ["id", "fecha", "monto", "nota"]
        .iter()
        .map(|name| FileColumn {
            name: (*name).to_owned(),
            data_type: "VARCHAR".to_owned(),
            has_values: true,
        })
        .collect();
    let personal = |text: &str| text.contains('@');
    let stats = form_stats(
        connection.as_mut(),
        scan(&path, &csv),
        Some(&dialect),
        (&columns, &columns),
        &personal,
    )
    .unwrap();
    let types: Vec<&str> = stats.iter().map(|stats| stats.data_type()).collect();
    assert_eq!(types, ["BIGINT", "VARCHAR", "DOUBLE", "VARCHAR"]);
    let odd = |place: usize| stats[place].odd().unwrap().1.to_string();
    assert_eq!(
        odd(1),
        "ventas.csv, record 2, column `fecha`: \"31/02/2026\""
    );
    // A value that looks personal is named by its cell alone.
    assert_eq!(odd(3), "ventas.csv, record 2, column `nota`");
}

#[test]
fn mg_req_0461_4_a_value_that_does_not_fit_fails_with_its_cell() {
    let csv = options();
    let batch = |dates: &[&str]| {
        let dates: ArrayRef = std::sync::Arc::new(StringArray::from(dates.to_vec()));
        RecordBatch::try_from_iter([("fecha", dates)]).unwrap()
    };
    let columns = [FormedColumn {
        raw: "fecha".to_owned(),
        data_type: DataType::Date32,
        shown: true,
    }];
    let of = |dates: &[&str]| {
        let scan = scan(Path::new("ventas.csv"), &csv);
        formed_batch(scan, 10, &batch(dates), &columns, &|_| false)
    };
    let read = of(&["03/02/2026", "2026-02-04"]).unwrap();
    let dates = cast(read.column(0), &DataType::Utf8).unwrap();
    let dates: Vec<_> = dates
        .as_string::<i32>()
        .iter()
        .flatten()
        .collect::<Vec<_>>();
    assert_eq!(dates, ["2026-02-03", "2026-02-04"]);
    let error = of(&["03/02/2026", "31/02/2026"]).unwrap_err();
    assert_eq!(error.code(), Some("MG-0423"));
    let cell = "ventas.csv, record 12, column `fecha`: \"31/02/2026\"";
    assert!(error.to_string().contains(cell), "{error}");
}

#[test]
fn mg_req_0461_4_a_record_is_counted_over_the_whole_file() {
    let folder = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-forms-long");
    let path = folder.join("ventas.csv");
    let text = format!("n\n{}x\n", "1,5\n".repeat(5_000));
    RealFileSystem.write(&path, text.as_bytes()).unwrap();
    let mut connection = RealDatabase::new(&folder.join("cache"))
        .connect(&DatabaseLocation::InMemory)
        .unwrap();
    let csv = options();
    let columns = [FileColumn {
        name: "n".to_owned(),
        data_type: "VARCHAR".to_owned(),
        has_values: true,
    }];
    let scan = scan(&path, &csv);
    let read = (&columns[..], &columns[..]);
    let stats = form_stats(connection.as_mut(), scan, None, read, &|_| false).unwrap();
    let odd = stats[0].odd().unwrap().1.to_string();
    assert_eq!(odd, "ventas.csv, record 5001, column `n`: \"x\"");
}

/// Without `dates`, a text is no date, not even one of ISO 8601.
#[test]
fn mg_req_0461_4_a_date_is_read_only_with_its_key() {
    let mut csv = options();
    csv.forms.dates = None;
    let dates: ArrayRef = std::sync::Arc::new(StringArray::from(vec!["2026-02-04"]));
    let batch = RecordBatch::try_from_iter([("fecha", dates)]).unwrap();
    let columns = [FormedColumn {
        raw: "fecha".to_owned(),
        data_type: DataType::Date32,
        shown: true,
    }];
    let scan = scan(Path::new("ventas.csv"), &csv);
    assert!(formed_batch(scan, 0, &batch, &columns, &|_| false).is_err());
}

#[test]
fn mg_req_0461_4_a_key_is_for_the_types_it_writes() {
    let forms = |dates: bool, decimal: bool| TextForms {
        dates: dates.then(|| "%d/%m/%Y".to_owned()),
        decimal: decimal.then(|| ",".to_owned()),
    };
    let read = |forms: TextForms| {
        [
            "BIGINT",
            "DOUBLE",
            "DATE",
            "TIMESTAMP",
            "VARCHAR",
            "BOOLEAN",
        ]
        .map(|data_type| in_forms(&forms, data_type))
    };
    assert_eq!(read(forms(false, false)), [false; 6]);
    let dates = [false, false, true, true, true, false];
    assert_eq!(read(forms(true, false)), dates);
    let numbers = [true, true, false, false, true, false];
    assert_eq!(read(forms(false, true)), numbers);
    assert_eq!(
        read(forms(true, true)),
        [true, true, true, true, true, false]
    );
}

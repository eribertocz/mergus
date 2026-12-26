//! The largest sheet that Excel allows is read with less than 1 GB of memory (MG-REQ-0461.9).

#![cfg(test)]

use std::fmt::Write as _;

use mergus_ports::real::{RealEnvironment, RealFileSystem, RealProcess, RealSpawner};
use mergus_ports::{Environment, FileSystem, Process, ProcessCommand, Spawner};
use mergus_source::ExcelOptions;

use super::property::package;
use super::read_at;

/// The rows of a sheet, with its header.
const ROWS: u32 = 1_048_576;

/// Set in the process that reads the sheet, to the path of the workbook.
const CHILD: &str = "MERGUS_TEST_EXCEL_MEMORY";

#[test]
fn mg_req_0461_9_the_largest_sheet_is_read_with_little_memory() {
    if let Some(path) = RealEnvironment.var(CHILD) {
        let read = read_at(path.as_ref(), &ExcelOptions::default(), None).unwrap();
        assert_eq!(read.rows.num_rows(), ROWS as usize - 1);
        let status = RealFileSystem.read("/proc/self/status".as_ref()).unwrap();
        let status = String::from_utf8(status).unwrap();
        let peak = status.lines().find_map(|line| line.strip_prefix("VmHWM:"));
        println!("peak {}", peak.unwrap().trim().trim_end_matches(" kB"));
        return;
    }
    let folder = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-excel-memory");
    let path = folder.join("largest.xlsx");
    RealFileSystem.write(&path, &package(&largest())).unwrap();
    // The memory is that of a process that reads the sheet and does nothing else.
    let this = "excel::memory::mg_req_0461_9_the_largest_sheet_is_read_with_little_memory";
    let child = RealProcess
        .run(&ProcessCommand {
            program: RealSpawner.current_exe().unwrap().display().to_string(),
            args: ["--exact", this, "--nocapture"].map(str::to_owned).to_vec(),
            current_dir: None,
            env: vec![(CHILD.to_owned(), path.display().to_string())],
            clear_env: false,
        })
        .unwrap();
    let output = String::from_utf8_lossy(&child.stdout);
    assert!(child.code == Some(0), "{output}");
    let peak = output.split("peak ").nth(1).unwrap();
    let kibibytes: u64 = peak.lines().next().unwrap().trim().parse().unwrap();
    assert!(kibibytes < 1_000_000_000 / 1024, "{kibibytes} KiB");
}

/// The rows of the largest sheet, as XML.
fn largest() -> String {
    let mut rows = String::from(
        "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>id</t></is></c>\
         <c r=\"B1\" t=\"inlineStr\"><is><t>name</t></is></c>\
         <c r=\"C1\" t=\"inlineStr\"><is><t>amount</t></is></c></row>",
    );
    for row in 2..=ROWS {
        write!(
            rows,
            "<row r=\"{row}\"><c r=\"A{row}\"><v>{row}</v></c>\
             <c r=\"B{row}\" t=\"inlineStr\"><is><t>customer {}</t></is></c>\
             <c r=\"C{row}\"><v>{}.25</v></c></row>",
            row % 1_000,
            row % 977
        )
        .unwrap();
    }
    rows
}

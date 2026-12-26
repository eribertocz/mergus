//! The largest sheet that Excel allows is read with less than 1 GB of memory (MG-REQ-0461.9).

use std::fmt::Write as _;
use std::process::Command;

use mergus_source::ExcelOptions;

use super::property::package;
use super::read_at;

/// The rows of a sheet, with its header.
const ROWS: u32 = 1_048_576;

/// Set in the process that reads the sheet, to the path of the workbook.
const CHILD: &str = "MERGUS_TEST_EXCEL_MEMORY";

#[test]
#[cfg(target_os = "linux")]
fn mg_req_0461_9_the_largest_sheet_is_read_with_little_memory() {
    if let Some(path) = std::env::var_os(CHILD) {
        let read = read_at(path.as_ref(), &ExcelOptions::default(), None).unwrap();
        assert_eq!(read.rows.num_rows(), ROWS as usize - 1);
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        let peak = status.lines().find_map(|line| line.strip_prefix("VmHWM:"));
        println!("peak {}", peak.unwrap().trim().trim_end_matches(" kB"));
        return;
    }
    let folder = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-excel-memory");
    let path = folder.join("largest.xlsx");
    std::fs::write(&path, package(&largest())).unwrap();
    // The memory is that of a process that reads the sheet and does nothing else.
    let this = "excel::memory::mg_req_0461_9_the_largest_sheet_is_read_with_little_memory";
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", this, "--nocapture"])
        .env(CHILD, &path)
        .output()
        .unwrap();
    let output = String::from_utf8_lossy(&child.stdout);
    assert!(child.status.success(), "{output}");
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

//! The few rows of a failed test, kept in the work folder until the test passes or its detail
//! expires (MG-REQ-0536.3, MG-REQ-0815): operations holds no row of a table of the company.

use std::collections::BTreeMap;
use std::path::PathBuf;

use mergus_ports::FileSystem;
use serde_json::Value;

use crate::journal::LineKind;
use crate::load::JournalLines;
use crate::settings::OpsSettings;

/// Keeps the failing rows of the run of `lines` in place of those of an earlier run, and forgets
/// those of each test that passed in it. A file that cannot be written or removed changes nothing
/// of the run.
pub(crate) fn keep(files: &dyn FileSystem, settings: &OpsSettings, lines: &JournalLines) {
    let environment = lines.environment();
    let of = |row: &Value| {
        let text = |key: &str| row[key].as_str().unwrap_or_default();
        OpsSettings::failing_rows_of(&environment, text("model"), text("test"))
    };
    let mut sampled: BTreeMap<String, String> = BTreeMap::new();
    let mut done: Vec<String> = Vec::new();
    for (kind, row) in &lines.lines {
        match kind {
            LineKind::FailingRow => {
                let rows = sampled.entry(of(row)).or_default();
                rows.push_str(&row.to_string());
                rows.push('\n');
            }
            LineKind::Quality if row["kind"] == "test" => done.push(of(row)),
            _ => {}
        }
    }
    if done.is_empty() && sampled.is_empty() {
        return;
    }
    done.extend(sampled.keys().cloned());
    remove(files, settings, |name| {
        done.iter().any(|test| name.starts_with(test.as_str()))
    });
    let folder = settings.failing_rows();
    if !sampled.is_empty() && files.create_dir_all(&folder).is_err() {
        return;
    }
    for (test, rows) in sampled {
        let file = folder.join(format!("{test}{}.jsonl", lines.run_id));
        let _ = files.write(&file, rows.as_bytes());
    }
}

/// Forgets the failing rows of `run_id`, whose detail expired.
pub(crate) fn expire(files: &dyn FileSystem, settings: &OpsSettings, run_id: &str) {
    let end = format!(".{run_id}.jsonl");
    remove(files, settings, |name| name.ends_with(&end));
}

/// Removes each file of failing rows whose name `chosen` chooses.
fn remove(files: &dyn FileSystem, settings: &OpsSettings, chosen: impl Fn(&str) -> bool) {
    let listed: Vec<PathBuf> = files.list_dir(&settings.failing_rows()).unwrap_or_default();
    for file in listed {
        let name = file.file_name().and_then(|name| name.to_str());
        if name.is_some_and(&chosen) {
            let _ = files.remove_file(&file);
        }
    }
}

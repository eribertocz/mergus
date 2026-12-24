//! The results a preview keeps, and the candidates of the runs it reads.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use arrow::array::{ArrayRef, RecordBatch, StringArray};
use arrow::ipc::writer::FileWriter;
use mergus_contracts::hash::{sha256, sha256_hex};
use mergus_ports::FileSystem;
use mergus_runtime::{CancelToken, Run};
use mergus_sim::SimFileSystem;

use crate::run_cycle::fixture::{at, end, project, root, tree};

/// A preview of `model` of the empty project `files`.
#[cfg(test)]
fn preview<'a>(files: &'a SimFileSystem, id: &str, model: &str) -> Run<'a> {
    Run::begin_preview(files, root(), id, CancelToken::new(), model).unwrap()
}

/// The Arrow file of one row, the text `row`.
#[cfg(test)]
fn arrow(row: &str) -> Vec<u8> {
    let column: ArrayRef = Arc::new(StringArray::from(vec![row]));
    let batch = RecordBatch::try_from_iter([("row", column)]).unwrap();
    let mut writer = FileWriter::try_new(Vec::new(), &batch.schema()).unwrap();
    writer.write(&batch).unwrap();
    writer.into_inner().unwrap()
}

/// Leaves a complete result of the row `row` in `directory`, of the project.
#[cfg(test)]
fn leave(files: &SimFileSystem, directory: &str, row: &str) {
    let dir = at(directory);
    let rows = arrow(row);
    files.create_dir_all(&dir).unwrap();
    files.write(&dir.join("result.arrow"), &rows).unwrap();
    // The checksum of a candidate, chained over its one block (MG-REQ-0707.1).
    let chained = [sha256(&[]).as_slice(), &rows].concat();
    let checksum = sha256_hex(&sha256(&chained));
    let document = format!("{{\"checksum\": \"{checksum}\"}}");
    files
        .write(&dir.join("complete.json"), document.as_bytes())
        .unwrap();
}

/// The results in `directory`, by the name of their folder.
#[cfg(test)]
fn kept(files: &SimFileSystem, directory: &str) -> Vec<String> {
    let all = tree(files, &at(directory));
    let results = all.iter().filter_map(|path| {
        let folder = path.strip_suffix("/result.arrow")?;
        Some(Path::new(folder).file_name()?.to_str()?.to_owned())
    });
    results.collect()
}

#[test]
fn mg_req_0680_3_a_preview_keeps_the_last_result_of_each_step() {
    const TOTALS: &str = ".mergus/work/previews/totals";
    let files = project(&[]);
    for name in ["aa", "bb", "cc", "dd"] {
        leave(&files, &format!("{TOTALS}/{name}"), name);
    }
    leave(&files, ".mergus/work/previews/other/ee", "ee");
    leave(&files, ".mergus/work/candidates/ff", "ff");
    let named = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        let pairs = pairs.iter();
        pairs
            .map(|(name, result)| ((*name).to_owned(), (*result).to_owned()))
            .collect()
    };

    let first = preview(&files, "run1", "totals");
    let available: Vec<&String> = first.available().iter().collect();
    assert_eq!(available, ["aa", "bb", "cc", "dd"]);
    let result = at(&format!("{TOTALS}/aa/result.arrow"));
    assert_eq!(first.result("aa"), result);
    // Another run is alive: nothing is deleted, whatever the record names.
    let second = preview(&files, "run2", "other");
    let all = named(&[("base", "aa"), ("sums", "bb"), ("gone", "cc")]);
    first.keep_previews(&all, &|_| true).unwrap();
    assert_eq!(kept(&files, TOTALS), ["aa", "bb", "cc", "dd"]);
    end(second);

    // Alone, it deletes the result no step names, that of the earlier text of a step and that
    // of a step its model no longer has; the results of the steps it did not compute stay.
    let changed = named(&[("sums", "dd")]);
    first
        .keep_previews(&changed, &|name| name != "gone")
        .unwrap();
    assert_eq!(kept(&files, TOTALS), ["aa", "dd"]);
    first.forget("dd").unwrap();
    assert_eq!(kept(&files, TOTALS), ["aa"]);
    end(first);
    assert_eq!(kept(&files, ".mergus/work/previews/other"), ["ee"]);
    assert_eq!(kept(&files, ".mergus/work/candidates"), ["ff"]);
}

#[test]
fn mg_req_0680_a_preview_reads_the_candidates_of_the_runs() {
    let files = project(&[]);
    leave(&files, ".mergus/work/candidates/aa", "aa");
    leave(&files, ".mergus/work/candidates/bb", "bb");
    leave(&files, ".mergus/work/candidates/dd", "dd");
    let result = |name: &str| at(&format!(".mergus/work/candidates/{name}/result.arrow"));
    files.write(&result("bb"), b"other").unwrap();
    files.write(&result("dd"), &arrow("other")).unwrap();
    let run = preview(&files, "run1", "totals");
    assert_eq!(run.candidate("aa").unwrap(), Some(result("aa")));
    assert!(run.candidate_is_whole("aa").unwrap());
    // Its end opens, and its rows are others.
    assert_eq!(run.candidate("dd").unwrap(), Some(result("dd")));
    assert!(!run.candidate_is_whole("dd").unwrap());
    assert_eq!(run.candidate("bb").unwrap(), None);
    assert_eq!(run.candidate("cc").unwrap(), None);
    end(run);
    // A result that is not complete is not deleted either: it is not the preview's.
    assert_eq!(kept(&files, ".mergus/work/candidates"), ["aa", "bb", "dd"]);
}

#[test]
fn mg_req_0707_a_run_deletes_only_the_damaged_results_it_reads() {
    const CANDIDATES: &str = ".mergus/work/candidates";
    let files = project(&[]);
    for name in ["aa", "bb", "cc"] {
        leave(&files, &format!("{CANDIDATES}/{name}"), name);
    }
    for name in ["bb", "cc"] {
        let result = at(&format!("{CANDIDATES}/{name}/result.arrow"));
        files.write(&result, &arrow("other")).unwrap();
    }
    let run = Run::begin(&files, root(), "run1", CancelToken::new()).unwrap();
    // Their ends open: the run takes the three.
    assert_eq!(run.available().len(), 3);
    let read = BTreeSet::from(["aa", "bb", "missing"].map(str::to_owned));
    let damaged = run.verify(&read).unwrap();
    assert_eq!(damaged, BTreeSet::from(["bb".to_owned()]));
    assert_eq!(kept(&files, CANDIDATES), ["aa", "cc"]);
    end(run);
}

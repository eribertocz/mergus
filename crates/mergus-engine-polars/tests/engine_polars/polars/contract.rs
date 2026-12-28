//! MG-REQ-0679 and MG-REQ-0708: what the engine does with a child that breaks the exchange, and
//! the names that cannot leave the run's work directory. No real interpreter runs here.

use std::path::{Path, PathBuf};

use mergus_engine_polars::{Model, PolarsError, model_dir};
use mergus_ports::real::RealFileSystem;
use mergus_ports::{CancelToken, FileSystem, Message, PortError, ProcessOutput};
use mergus_sim::{SimFileSystem, SimPython};

use super::damaged::frame;
use super::{Table, execute, floats, plan, reads, scratch};
use mergus_engine_polars::{Source, plan_model};

/// The model `name`, of one step, in a simulated file system.
#[cfg(test)]
pub fn simulated(name: &str) -> (SimFileSystem, Model) {
    let files = SimFileSystem::new();
    let module = PathBuf::from("/project/models/model.py");
    files.create_dir_all(Path::new("/project/models")).unwrap();
    files.write(&module, b"").unwrap();
    let model = Model {
        name: name.to_owned(),
        module,
        lib: PathBuf::from("/project/lib"),
        steps: vec![reads(
            "in_usd",
            "joined",
            Source::Input("joined".to_owned()),
        )],
    };
    (files, model)
}

/// A child that says `stdout`, then ends with `code`.
#[cfg(test)]
pub fn child(stdout: Vec<u8>, code: i32) -> SimPython {
    let python = SimPython::new();
    let output = ProcessOutput {
        code: Some(code),
        stdout,
        stderr: b"Segmentation fault".to_vec(),
    };
    python.record_conversation("/work/polars/sales", output);
    python
}

#[test]
fn mg_req_0679_a_child_without_a_valid_report_is_a_child_error() {
    let (files, model) = simulated("sales");
    let work = Path::new("/work");
    let ok = br#"{"status": "ok"}"#;
    let cases = [
        (child(Vec::new(), -11), "Segmentation fault"),
        (child(frame(b'S', ok)[..12].to_vec(), 0), "exit code 0"),
        (child(frame(b'S', ok), 1), "exit code 1"),
        (
            child(frame(b'S', b"{\"status\": "), 0),
            "its exchange failed",
        ),
        (child(frame(b'S', b"{\"status\": \"sound\"}"), 0), "sound"),
        (child(frame(b'X', b""), 0), "unknown frame"),
        (child(frame(b'S', ok), 0), "it gave no schema"),
    ];
    for (python, expected) in cases {
        let error = plan(&python, &files, &model, work).unwrap_err();
        assert!(
            matches!(&error, PolarsError::Child { reason, .. } if reason.to_string().contains(expected)),
            "{expected}: {error:?}"
        );
        assert_eq!(error.code(), None);
        assert!(!files.exists(Path::new("/work/polars/sales")).unwrap());
    }
}

/// A child asks only for what its model reads.
#[test]
fn mg_req_0679_a_child_that_asks_for_another_input_is_a_child_error() {
    let (files, model) = simulated("sales");
    let joined = Table::joined();
    for (question, expected) in [
        (
            r#"{"reading": 1, "input": "salaries", "columns": []}"#,
            "no input `salaries`",
        ),
        (
            r#"{"reading": 1, "input": "joined", "columns": ["iban"]}"#,
            "iban",
        ),
    ] {
        let python = child(frame(b'N', question.as_bytes()), 0);
        let inputs = [("joined", &joined)];
        let error = execute(&python, &files, &model, &inputs, Path::new("/work")).unwrap_err();
        assert!(
            matches!(&error, PolarsError::Child { reason, .. } if reason.to_string().contains(expected)),
            "{error:?}"
        );
    }
    assert!(joined.readings().is_empty());
}

#[test]
fn mg_req_0688_a_machine_that_cannot_confine_is_mg_0649() {
    let error = PolarsError::from(PortError::Unconfined(Message::said("no Landlock")));
    assert_eq!(error.code(), Some("MG-0649"));
    assert_eq!(error.to_string(), "no Landlock");
}

#[test]
fn mg_req_0679_names_never_leave_the_work_directory() {
    let work = scratch("contract-names");
    let outside = work.join("outside");
    RealFileSystem.create_dir_all(&outside).unwrap();
    let absolute = outside.display().to_string();
    for name in ["..", ".", "", "a/b", absolute.as_str(), "a\\b", "C:"] {
        if cfg!(not(windows)) && (name == "C:" || name == "a\\b") {
            // `\` and `C:` are plain characters of a name outside Windows.
            continue;
        }
        assert!(
            matches!(model_dir(&work, name), Err(PolarsError::InvalidName { .. })),
            "{name:?}"
        );
        let (_, model) = simulated(name);
        let error = plan(&child(Vec::new(), 0), &RealFileSystem, &model, &work);
        assert!(matches!(error, Err(PolarsError::InvalidName { .. })));
    }
    // Nothing outside the model's directory was removed.
    assert!(RealFileSystem.exists(&outside).unwrap());
    let good = model_dir(&work, "sales").unwrap();
    assert_eq!(good, work.join("polars").join("sales"));
}

#[test]
fn mg_req_0708_cancel_cleans_and_exits_7() {
    // The engine's part of a cancelled run: the running child is stopped, the model's directory
    // is deleted, and the error is the typed cancellation, with no code, that the run maps to
    // exit code 7.
    let (files, model) = simulated("sales");
    let work = Path::new("/work");
    let python = SimPython::new();
    python.record_cancelled_conversation("/work/polars/sales");
    let schemas = [("joined".to_owned(), floats(&["amount"]))].into();
    let cancel = CancelToken::new();
    let error = plan_model(&python, &files, &model, &schemas, work, &cancel).unwrap_err();
    assert!(matches!(error, PolarsError::Cancelled), "{error:?}");
    assert_eq!(error.code(), None);
    assert!(cancel.is_cancelled());
    assert!(!files.exists(Path::new("/work/polars/sales")).unwrap());
    // With the token set, a model starts no child and writes nothing.
    let error = plan_model(&python, &files, &model, &schemas, work, &cancel).unwrap_err();
    assert!(matches!(error, PolarsError::Cancelled), "{error:?}");
    assert_eq!(python.runs().len(), 1);
    assert!(!files.exists(Path::new("/work/polars/sales")).unwrap());
}

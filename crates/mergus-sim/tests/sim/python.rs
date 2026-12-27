//! MG-REQ-0611: the simulated `Python` port replays the trees recorded from the real one in
//! `crates/mergus-ports/tests/fixtures/python/`, and runs nothing.
//! MG-REQ-0679: it replays the recorded output of each program it is asked to run, and what the
//! child of each conversation says.
//! MG-REQ-0708: it replays a conversation cancelled while its child ran.

use std::path::{Path, PathBuf};

use mergus_ports::{
    CancelToken, Conversation, Message, Operation, Place, PortError, PortName, ProcessOutput,
    Python, PythonTree,
};
use mergus_sim::SimPython;

const MODEL: &str = include_str!("../../../mergus-ports/tests/fixtures/python/model.py");
const MODEL_TREE: &str = include_str!("../../../mergus-ports/tests/fixtures/python/model.json");

#[test]
fn mg_req_0611_sim_replays_recorded_trees() {
    let python = SimPython::new();
    python.record(MODEL, MODEL_TREE);
    // The model's imports would fail and it raises at import: its tree is still read.
    let tree = python.parse(MODEL).unwrap();
    assert_eq!(tree, PythonTree::from_json(MODEL_TREE).unwrap());
    let modules: Vec<_> = tree.imports.iter().map(|i| i.module.as_deref()).collect();
    assert_eq!(
        modules,
        [
            Some("polars"),
            Some("helpers"),
            Some("mergus_module_that_does_not_exist")
        ]
    );
    assert_eq!(
        python.parse("x = 1\n"),
        Err(PortError::NotFound(Place::new(
            PortName::Python,
            Operation::AnswerFrom,
            "a recorded Python tree for the source of 6 bytes whose first line is `x = 1`"
        )))
    );
}

#[test]
fn mg_req_0611_sim_replays_recorded_syntax_errors() {
    let python = SimPython::new();
    python.record(
        "def f(:\n",
        r#"{"error":{"column":7,"line":1,"message":"invalid syntax"},"version":1}"#,
    );
    assert_eq!(
        python.parse("def f(:\n"),
        Err(PortError::PythonSyntax {
            message: "invalid syntax".to_owned(),
            line: Some(1),
            column: Some(7),
        })
    );
}

#[test]
fn mg_req_0679_sim_replays_recorded_runs() {
    let python = SimPython::new();
    let args = vec!["plan".to_owned()];
    let output = ProcessOutput {
        code: Some(0),
        stdout: b"{\"status\": \"ok\"}".to_vec(),
        stderr: Vec::new(),
    };
    python.record_run("print(1)\n", &args, "/work/step", output.clone());
    assert_eq!(
        python.run("print(1)\n", &args, Path::new("/work/step")),
        Ok(output)
    );
    // Another directory is another run, which has no recorded output.
    assert!(matches!(
        python.run("print(1)\n", &args, Path::new("/work/other")),
        Err(PortError::NotFound(_))
    ));
    assert_eq!(
        python.runs(),
        [
            (
                "print(1)\n".to_owned(),
                args.clone(),
                PathBuf::from("/work/step")
            ),
            ("print(1)\n".to_owned(), args, PathBuf::from("/work/other")),
        ]
    );
}

/// The conversation of the program `print(1)` in `/work/step`.
#[cfg(test)]
fn conversation(cancel: &CancelToken) -> Conversation<'_> {
    Conversation {
        script: "print(1)\n",
        current_dir: Path::new("/work/step"),
        cancel,
    }
}

#[test]
fn mg_req_0679_sim_replays_recorded_conversations() {
    let python = SimPython::new();
    let cancel = CancelToken::new();
    // Nothing is recorded yet.
    assert!(matches!(
        python.converse(&conversation(&cancel), &mut |_, _| Ok(())),
        Err(PortError::NotFound(_))
    ));
    let output = ProcessOutput {
        code: Some(3),
        stdout: b"hello".to_vec(),
        stderr: b"done".to_vec(),
    };
    python.record_conversation("/work/step", output);
    let mut heard = String::new();
    let ended = python.converse(&conversation(&cancel), &mut |from, to| {
        from.read_to_string(&mut heard)
            .and_then(|_| to.write_all(b"an answer"))
            .map_err(|error| PortError::Failed(Message::said(error)))
    });
    assert_eq!(heard, "hello");
    let expected = ProcessOutput {
        code: Some(3),
        stdout: Vec::new(),
        stderr: b"done".to_vec(),
    };
    assert_eq!(ended, Ok(expected));
    // The caller's error ends it.
    let failed = PortError::Failed(Message::said("enough"));
    assert_eq!(
        python.converse(&conversation(&cancel), &mut |_, _| Err(failed.clone())),
        Err(failed)
    );
}

#[test]
fn mg_req_0708_sim_replays_a_cancelled_conversation() {
    let python = SimPython::new();
    python.record_cancelled_conversation("/work/step");
    // Ctrl-C arrives while the child runs: the token is set and the conversation is cancelled.
    let cancel = CancelToken::new();
    for _ in 0..2 {
        // The second time the token is already set, and no child starts.
        assert_eq!(
            python.converse(&conversation(&cancel), &mut |_, _| Ok(())),
            Err(PortError::Cancelled)
        );
        assert!(cancel.is_cancelled());
    }
    assert_eq!(
        python.runs(),
        [(
            "print(1)\n".to_owned(),
            Vec::new(),
            PathBuf::from("/work/step")
        )]
    );
}

#[test]
fn mg_req_0688_7_a_child_that_fails_for_another_reason_is_not_allowed() {
    let python = SimPython::new();
    let dir = Path::new("/work/step");
    // Nothing names a command to run: the failure is given as it is.
    assert!(mergus_sim::allow_confined(&python, dir).is_err());
    let ended = ProcessOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    python.record_conversation(dir, ended);
    assert_eq!(mergus_sim::allow_confined(&python, dir), Ok(()));
}

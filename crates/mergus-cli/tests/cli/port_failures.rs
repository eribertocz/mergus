//! MG-REQ-0153: each kind of port failure has a code of the catalog, with the exit code and
//! the retry the rule gives it, and the real binary explains it.

use mergus_ports::real::RealProcess;
use mergus_ports::{Process, ProcessCommand};

#[test]
fn mg_req_0153_port_failures_are_typed() {
    let kinds = [
        ("MG-0104", 3, "yes"),
        ("MG-0105", 3, "yes"),
        ("MG-0106", 3, "yes"),
        ("MG-0107", 6, "no"),
        ("MG-0108", 1, "no"),
        ("MG-0109", 1, "no"),
    ];
    for (code, exit_code, retryable) in kinds {
        let command = ProcessCommand {
            program: env!("CARGO_BIN_EXE_mergus").to_owned(),
            args: vec!["explain".to_owned(), code.to_owned()],
            ..ProcessCommand::default()
        };
        let output = RealProcess.run(&command).unwrap();
        let text = String::from_utf8(output.stdout).unwrap();
        assert_eq!(output.code, Some(0), "{text}");
        assert!(text.starts_with(&format!("# {code} · ")), "{text}");
        let facts = format!("- Exit code: {exit_code}\n- Retryable: {retryable}\n");
        assert!(text.contains(&facts), "{text}");
        assert!(text.contains("- Rules: MG-REQ-0153\n"), "{text}");
    }
}

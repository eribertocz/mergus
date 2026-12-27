//! The logging API takes metadata only (MG-REQ-1103).

#[cfg(test)]
use crate::common;

use std::time::Duration;

use common::{FILES, RUN, clock, settings, temp_root};
use mergus_contracts::TraceId;
use mergus_ops::{Code, Field, Level, Log, Name, OpsError};
use mergus_ports::FileSystem;
use serde_json::{Value, json};

#[test]
fn mg_req_1103_log_api_rejects_row_values() {
    let root = temp_root("log-refused");
    let settings = settings(&root);
    // Values read from a row are not names or codes: the API refuses them.
    let long = "a".repeat(201);
    for value in [
        "alice@example.com",
        "Jane Doe",
        "+34 600 000 000",
        "",
        &long,
        "caf\u{e9}",
    ] {
        let refused = Name::new(value);
        assert!(
            matches!(refused, Err(OpsError::LogValue { what: "name", .. })),
            "{value:?}"
        );
    }
    for value in ["MG-12", "MG-12345", "mg-1101", "1101"] {
        let refused = Code::new(value);
        assert!(
            matches!(refused, Err(OpsError::LogValue { what: "code", .. })),
            "{value:?}"
        );
    }
    // Nothing was written.
    assert!(!FILES.exists(&settings.log(RUN)).unwrap());
}

#[test]
fn mg_req_1103_log_line_holds_metadata() {
    let root = temp_root("log");
    let settings = settings(&root);
    let clock = clock();
    let mut log = Log::new(&FILES, &clock, &settings, RUN);
    let name = |text: &str| Name::new(text).unwrap();
    let fields = [
        (name("model"), Field::Name(name("staging.orders_v2:a/b-c"))),
        (name("rows"), Field::Count(42)),
        (
            name("duration_ms"),
            Field::Duration(Duration::from_micros(1_999)),
        ),
        (name("code"), Field::Code(Code::new("MG-1101").unwrap())),
    ];
    log.write(Level::Warn, &name("step_finished"), &fields)
        .unwrap();
    let text = String::from_utf8(FILES.read(&settings.log(RUN)).unwrap()).unwrap();
    let line: Value = serde_json::from_str(text.trim_end()).unwrap();
    let fields = json!({"model": "staging.orders_v2:a/b-c", "rows": 42, "duration_ms": 1, "code": "MG-1101"});
    let expected = json!({
        "run_id": RUN,
        "timestamp": "2026-11-22T23:15:14.000Z",
        "level": "warn",
        "event": "step_finished",
        "message": "step_finished",
        "fields": fields,
    });
    assert_eq!(line, expected);
    // MG-REQ-1128.1: the caller gets the same line, to write it to standard error too.
    assert_eq!(log.take_written(), [text.trim_end()]);
    assert!(log.take_written().is_empty());
    // MG-REQ-1458.1: with a trace, every line has it.
    let trace = "0af7651916cd43dd8448eb211c80319c";
    let given = TraceId::parse(&format!("00-{trace}-b7ad6b7169203331-01"));
    let mut log = log.traced(given);
    log.write(Level::Info, &name("traced"), &[]).unwrap();
    let line: Value = serde_json::from_str(&log.take_written()[0]).unwrap();
    assert_eq!(line["trace_id"], trace);
    let path = root.join(".mergus/ops/logs").join(format!("{RUN}.jsonl"));
    assert_eq!(settings.log(RUN), path);
}

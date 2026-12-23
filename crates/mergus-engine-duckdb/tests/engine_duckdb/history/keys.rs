//! Keys a history run cannot apply: repeated (MG-REQ-0663.7) or NULL (MG-REQ-0663.8). A
//! repeated key is reported by its column and count, never its value (MG-REQ-1103).

use mergus_engine_duckdb::{Deletes, EngineError, HistoryInput, apply_history};
use mergus_ports::{SqlValue, sql};

use super::{
    APRIL, CURRENT, END, MARCH, ON_MARCH, history, input, segment_city, session, version, versions,
};

#[test]
fn mg_req_0662_repeated_key_fails_and_changes_nothing() {
    let mut session = session();
    input(session.as_mut(), "(1, NULL, 'a', 'x')");
    let run = |at| history(segment_city(), Deletes::Close, HistoryInput::Other, at);
    apply_history(session.as_mut(), &run(MARCH)).unwrap();
    input(session.as_mut(), "(1, NULL, 'b', 'x'), (1, NULL, 'c', 'x')");
    let error = apply_history(session.as_mut(), &run(APRIL)).unwrap_err();
    assert!(matches!(
        &error,
        EngineError::HistoryRepeatedKey { count: 1, .. }
    ));
    assert!(
        error.to_string().contains("has 1 value of the key `id`"),
        "{error}"
    );
    assert_eq!(error.code(), Some("MG-0608"));
    let unchanged = vec![version(1, Some("a"), ON_MARCH, END, CURRENT)];
    assert_eq!(versions(session.as_mut()), unchanged);
}

#[test]
fn mg_req_0663_null_key_fails_and_writes_nothing() {
    let mut session = session();
    input(
        session.as_mut(),
        "(1, NULL, 'a', 'x'), (NULL, NULL, 'b', 'y')",
    );
    let run = history(segment_city(), Deletes::Close, HistoryInput::Other, MARCH);
    let error = apply_history(session.as_mut(), &run).unwrap_err();
    assert!(matches!(&error, EngineError::HistoryNullKey { key, .. } if key == "id"));
    assert_eq!(error.code(), Some("MG-0610"));
    assert!(
        session
            .query_arrow(&sql!("SELECT * FROM dim"), &[])
            .is_err()
    );
}

#[test]
fn mg_req_1103_repeated_key_names_column_not_value() {
    let mut session = session();
    input(
        session.as_mut(),
        "(7041, NULL, 'a', 'x'), (7041, NULL, 'b', 'y'), (9352, NULL, 'c', 'z'), \
         (9352, NULL, 'd', 'w'), (1, NULL, 'e', 'v')",
    );
    let run = history(segment_city(), Deletes::Close, HistoryInput::Other, MARCH);
    let error = apply_history(session.as_mut(), &run).unwrap_err();
    assert!(matches!(
        &error,
        EngineError::HistoryRepeatedKey { table, column, count }
            if table == "dim" && column == "id" && *count == 2
    ));
    let shown = format!("{error} {error:?}");
    assert!(
        !shown.contains("7041") && !shown.contains("9352"),
        "{shown}"
    );
    assert!(shown.contains("has 2 values of the key `id`"), "{shown}");
}

#[test]
fn mg_req_1103_log_api_rejects_row_values() {
    // Row values that look like personal data never reach the error a run reports, so they
    // cannot reach diagnostics or the journal.
    let values = ["alice@example.com", "Jane Doe", "+34 600 000 000"];
    let mut session = session();
    session
        .execute(
            &sql!("CREATE TABLE src (id VARCHAR, segment VARCHAR, city VARCHAR)"),
            &[],
        )
        .unwrap();
    for value in values {
        let insert = sql!("INSERT INTO src VALUES (?, 'a', 'x'), (?, 'b', 'y')");
        let row = SqlValue::Text(value.to_owned());
        session.execute(&insert, &[row.clone(), row]).unwrap();
    }
    let run = history(segment_city(), Deletes::Close, HistoryInput::Other, MARCH);
    let error = apply_history(session.as_mut(), &run).unwrap_err();
    assert!(matches!(
        &error,
        EngineError::HistoryRepeatedKey { count: 3, .. }
    ));
    let shown = format!("{error} {error:?}");
    for value in values {
        assert!(!shown.contains(value), "{shown}");
    }
}

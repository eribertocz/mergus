//! The statements that a cancelled token interrupts.

use std::time::Duration;

use arrow::array::AsArray as _;

use super::RealDatabase;
use crate::{CancelToken, Database as _, DatabaseLocation, PortError, sql};

#[test]
fn mg_req_0708_1_a_running_statement_is_interrupted() {
    let database = RealDatabase::new(&std::env::temp_dir());
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    let cancel = CancelToken::new();
    connection.interrupt_on(&cancel);
    // A statement that fails before the token is set keeps its own error.
    let error = connection.execute(&sql!("SELECT * FROM nowhere"), &[]);
    assert!(matches!(error, Err(PortError::Failed(_))), "{error:?}");
    let setter = cancel.clone();
    let watcher = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        setter.cancel();
    });
    let forever = sql!(
        "SELECT count(*) FROM range(1000000) a, range(1000000) b WHERE a.range + b.range = -1"
    );
    assert_eq!(
        connection.query_arrow(&forever, &[]).unwrap_err(),
        PortError::Cancelled
    );
    watcher.join().unwrap();
    // Once it is set, nothing runs.
    assert_eq!(
        connection.execute(&sql!("CREATE TABLE made (id BIGINT)"), &[]),
        Err(PortError::Cancelled)
    );
    let made = sql!("SELECT count(*)::VARCHAR FROM duckdb_tables()");
    connection.interrupt_on(&CancelToken::new());
    let rows = connection.query_arrow(&made, &[]).unwrap();
    assert_eq!(rows[0].column(0).as_string::<i32>().value(0), "0");
}

//! The rows of a query given batch by batch by the real DuckDB.

use arrow::array::AsArray;
use arrow::datatypes::Int64Type;
use mergus_ports::real::RealDatabase;
use mergus_ports::{Database, DatabaseLocation, Message, PortError, SqlValue, sql};

#[test]
fn mg_req_0279_each_batch_is_given_once_in_order() {
    let database = RealDatabase::new(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")));
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    let query = sql!("SELECT range AS id FROM range(?) ORDER BY id");
    let (mut batches, mut ids) = (0, Vec::new());
    connection
        .query_arrow_each(&query, &[SqlValue::Integer(5_000)], &mut |batch| {
            batches += 1;
            ids.extend_from_slice(batch.column(0).as_primitive::<Int64Type>().values());
            Ok(())
        })
        .unwrap();
    assert!(batches > 1, "{batches}");
    assert_eq!(ids, (0..5_000).collect::<Vec<i64>>());
    // A failure of the reader ends the query and is returned as it is.
    let stopped = PortError::Failed(Message::said("stopped"));
    let result = connection.query_arrow_each(&query, &[SqlValue::Integer(5_000)], &mut |_| {
        Err(stopped.clone())
    });
    assert_eq!(result, Err(stopped));
}

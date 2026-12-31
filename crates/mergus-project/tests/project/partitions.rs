//! Tests of the period of each row, `date_trunc('<grain>', <column>)`.

use mergus_project::PartitionBy;

#[test]
fn mg_req_0658_partition_by_in_duckdb_syntax() {
    let sold = PartitionBy::parse(" DATE_TRUNC ( 'day' , sold ) ").unwrap();
    assert_eq!(sold.to_string(), "date_trunc('day', sold)");
    for other in [
        "sold:day",
        "date_trunc('hour', sold)",
        "date_trunc('day', Sold At)",
        "date_trunc(day, sold)",
        "date_part('day', sold)",
        "sold",
    ] {
        assert_eq!(PartitionBy::parse(other), None, "{other}");
    }
}

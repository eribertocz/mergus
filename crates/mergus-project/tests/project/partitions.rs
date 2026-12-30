//! Tests of `partition_by`, the period of each row (MG-REQ-0658).

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{Effective, LayoutError, PartitionBy, read_layout, read_model_options};
use mergus_sim::SimFileSystem;

/// The effective `partition_by` of the model `orders` whose folder file gives it `value`.
#[cfg(test)]
fn effective(value: &str) -> Result<serde_json::Value, LayoutError> {
    let (files, root) = (SimFileSystem::new(), Path::new("/project"));
    let models = root.join("code/models");
    files.create_dir_all(&models)?;
    files.write(&models.join("orders.sql"), b"")?;
    let text = format!("[orders]\npartition_by = {value}\n");
    files.write(&models.join("mergus.toml"), text.as_bytes())?;
    let model = read_model_options(&files, root, &read_layout(&files, root)?)?.remove(0);
    match model.options.get("partition_by") {
        Some(Effective::Single(setting)) => Ok(setting.value.clone()),
        other => panic!("{other:?}"),
    }
}

/// Only `date_trunc` of a grain and a column is a period; any other value, the form of a former
/// version among them (MG-REQ-1546.1), is one error that shows it.
#[test]
fn mg_req_0658_partition_by_in_duckdb_syntax() {
    let sold = PartitionBy::parse(" DATE_TRUNC ( 'day' , sold ) ").unwrap();
    assert_eq!(sold.to_string(), "date_trunc('day', sold)");
    let read = effective("\" DATE_TRUNC ( 'day' , sold ) \"").unwrap();
    assert_eq!(read, "date_trunc('day', sold)");
    for other in [
        "sold:day",
        "date_trunc('hour', sold)",
        "date_trunc('day', Sold At)",
        "date_trunc(day, sold)",
        "date_part('day', sold)",
        "Sold At:day",
        "sold",
    ] {
        assert_eq!(PartitionBy::parse(other), None, "{other}");
        let Err(LayoutError::Invalid(found)) = effective(&format!("\"{other}\"")) else {
            panic!("{other} is valid");
        };
        assert_eq!(found.len(), 1, "{other}: {found:?}");
        assert_eq!((found[0].code(), found[0].line()), ("MG-0640", Some(2)));
        let message = found[0].to_string();
        for part in [
            "`code/models/mergus.toml`",
            "`date_trunc('<grain>', <column>)`",
        ] {
            assert!(message.contains(part), "{message}");
        }
    }
}

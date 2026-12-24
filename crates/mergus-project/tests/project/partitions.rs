//! Tests of the deprecated `partition_by` of folder `mergus.toml` files.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{DeprecatedPartition, PartitionBy, deprecated_partitions};
use mergus_sim::SimFileSystem;

/// The deprecated forms of a simulated project holding `files`, relative to the root.
#[cfg(test)]
fn found(files: &[(&str, &str)]) -> Vec<DeprecatedPartition> {
    let (files_of, root) = (SimFileSystem::new(), Path::new("/project"));
    for (path, contents) in files {
        let path = root.join(path);
        files_of.create_dir_all(path.parent().unwrap()).unwrap();
        files_of.write(&path, contents.as_bytes()).unwrap();
    }
    deprecated_partitions(&files_of, root).unwrap()
}

/// The deprecated form `written` of `text`, the file at `path`, whose place is `line` and `key`.
#[cfg(test)]
fn at((path, text): (&str, &str), line: usize, key: &str, written: &str) -> DeprecatedPartition {
    let start = text.find(written).unwrap();
    let (column, grain) = written[1..written.len() - 1].split_once(':').unwrap();
    DeprecatedPartition {
        path: path.to_owned(),
        line,
        key: key.to_owned(),
        span: start..start + written.len(),
        by: PartitionBy {
            column: column.to_owned(),
            grain: grain.to_owned(),
        },
    }
}

/// Each deprecated `partition_by` is found where it is written: the file of a folder before
/// those of its subfolders, those of a file in the order of its text.
#[test]
fn mg_req_0658_2_the_deprecated_partitions_are_found_where_they_are() {
    let root = (
        "models/mergus.toml",
        "[zebra]\npartition_by = \"day:month\"\n\n[ant]\npartition_by = 'sold:day'\n\
         [new]\npartition_by = \"date_trunc('day', sold)\"\n[none]\nchecks = {}\n",
    );
    let inner = (
        "models/a/mergus.toml",
        "[deep]\npartition_by = \"at:year\"\n",
    );
    let files = [
        inner,
        ("models/a/other.toml", inner.1),
        ("models/b/mergus.toml", "not TOML"),
        root,
    ];
    assert_eq!(
        found(&files),
        [
            at(root, 2, "zebra.partition_by", "\"day:month\""),
            at(root, 5, "ant.partition_by", "'sold:day'"),
            at(inner, 2, "deep.partition_by", "\"at:year\""),
        ]
    );
    // A project without models has none.
    assert_eq!(found(&[("project.toml", "name = \"shop\"\n")]), []);
}

/// Any other expression, column or grain is no period.
#[test]
fn mg_req_0658_1_only_a_column_and_a_grain_make_a_period() {
    let sold = PartitionBy::parse(" DATE_TRUNC ( 'day' , sold ) ").unwrap();
    assert_eq!(sold.to_string(), "date_trunc('day', sold)");
    assert_eq!(PartitionBy::parse("sold:day"), Some(sold));
    for other in [
        "date_trunc('hour', sold)",
        "date_trunc('day', Sold At)",
        "date_trunc(day, sold)",
        "date_part('day', sold)",
        "sold:hour",
        "Sold At:day",
        "sold",
    ] {
        assert_eq!(PartitionBy::parse(other), None, "{other}");
    }
}

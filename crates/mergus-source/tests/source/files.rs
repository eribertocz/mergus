//! Tests of the files of a file table and their hive columns (MG-REQ-0452).

use std::error::Error;
use std::path::Path;

use mergus_ports::{FileSystem, Timestamp};
use mergus_sim::SimFileSystem;
use mergus_source::{FileTable, ListedFile, ListingError, hive_partitions, list_files};

/// The result of a check: a failed step of the simulated file system is an error.
type Checked<T = ()> = Result<T, Box<dyn Error>>;

const LOCATION: &str = "/project/data/exports";

fn table() -> FileTable<'static> {
    FileTable {
        source_name: "exports",
        table: "orders",
        location: "data/exports",
        directory: Path::new(LOCATION),
    }
}

/// A file system holding each `(path, contents)` under the location.
fn files(entries: &[(&str, &str)]) -> Checked<SimFileSystem> {
    let fs = SimFileSystem::new();
    fs.create_dir_all(Path::new(LOCATION))?;
    for (path, contents) in entries {
        let path = Path::new(LOCATION).join(path);
        fs.create_dir_all(path.parent().ok_or("no parent")?)?;
        fs.write(&path, contents.as_bytes())?;
    }
    Ok(fs)
}

fn globs(globs: &[&str]) -> Vec<String> {
    globs.iter().map(|glob| (*glob).to_owned()).collect()
}

/// The relative paths `globs` list in `fs`.
fn listed(fs: &SimFileSystem, patterns: &[&str]) -> Checked<Vec<String>> {
    let listing = list_files(fs, table(), &globs(patterns))?;
    Ok(listing.files.into_iter().map(|file| file.path).collect())
}

#[test]
fn mg_req_0452_file_listing() -> Checked {
    globs_and_levels()?;
    hidden_links_and_duplicates()?;
    order_size_and_time()?;
    missing_location_and_no_match()?;
    hive_columns()?;
    Ok(())
}

/// MG-REQ-0452.1: `/` everywhere, `*` and `?` within one level, `**` across levels, `[...]`,
/// case-sensitive, and a glob without wildcards names one file.
fn globs_and_levels() -> Checked {
    let fs = files(&[
        ("orders/a.csv", "1"),
        ("orders/b1.csv", "2"),
        ("orders/2026/c.csv", "3"),
        ("archive/orders_1.csv.gz", "4"),
        ("archive/2025/12/orders_2.csv.gz", "5"),
        ("Orders/d.csv", "6"),
        ("legacy/data.txt", "7"),
    ])?;
    assert_eq!(
        listed(&fs, &["orders/*.csv"])?,
        ["orders/a.csv", "orders/b1.csv"]
    );
    assert_eq!(listed(&fs, &["orders/?.csv"])?, ["orders/a.csv"]);
    assert_eq!(listed(&fs, &["orders/b[0-9].csv"])?, ["orders/b1.csv"]);
    assert_eq!(
        listed(&fs, &["orders/**/*.csv"])?,
        ["orders/2026/c.csv", "orders/a.csv", "orders/b1.csv"]
    );
    assert_eq!(
        listed(&fs, &["archive/**/orders_*.csv.gz"])?,
        ["archive/2025/12/orders_2.csv.gz", "archive/orders_1.csv.gz"]
    );
    assert_eq!(listed(&fs, &["Orders/*.csv"])?, ["Orders/d.csv"]);
    assert_eq!(listed(&fs, &["legacy/data.txt"])?, ["legacy/data.txt"]);
    assert_eq!(listed(&fs, &["legacy/data"])?, Vec::<String>::new());
    Ok(())
}

/// MG-REQ-0452.2: names starting with `.` or `_` are skipped with what is under them,
/// links are not followed, and a file matched by two globs counts once.
fn hidden_links_and_duplicates() -> Checked {
    let fs = files(&[
        ("orders/a.csv", "1"),
        ("orders/.b.csv", "2"),
        ("orders/_c.csv", "3"),
        ("orders/.cache/d.csv", "4"),
        ("orders/_tmp/e.csv", "5"),
        ("elsewhere/f.csv", "6"),
    ])?;
    let location = Path::new(LOCATION);
    fs.symlink(
        &location.join("elsewhere/f.csv"),
        &location.join("orders/link.csv"),
    )?;
    fs.symlink(&location.join("elsewhere"), &location.join("orders/linked"))?;
    assert_eq!(listed(&fs, &["orders/**"])?, ["orders/a.csv"]);
    assert_eq!(
        listed(&fs, &["orders/*.csv", "**/a.csv", "orders/a.csv"])?,
        ["orders/a.csv"]
    );
    Ok(())
}

/// MG-REQ-0452.3 and MG-REQ-0452.4: ordered by relative path byte by byte, each with its
/// size and its modification time truncated to the second.
fn order_size_and_time() -> Checked {
    let fs = files(&[
        ("b.csv", "12345"),
        ("a/z.csv", ""),
        ("B.csv", "1"),
        ("é.csv", "12"),
        ("a.csv", "123"),
    ])?;
    let at = |path: &str, nanos: i128| {
        fs.set_modified(
            &Path::new(LOCATION).join(path),
            Timestamp::from_unix_nanos(nanos),
        );
    };
    at("b.csv", 1_767_225_600_999_999_999);
    at("a.csv", -1);
    let listing = list_files(&fs, table(), &globs(&["**/*.csv"]))?;
    let file = |path: &str, size: u64, modified: i64| ListedFile {
        path: path.to_owned(),
        size,
        modified,
    };
    assert_eq!(
        listing.files,
        [
            file("B.csv", 1, 0),
            file("a.csv", 3, -1),
            file("a/z.csv", 0, 0),
            file("b.csv", 5, 1_767_225_600),
            file("é.csv", 2, 0),
        ]
    );
    assert_eq!(listing.report(), None);
    Ok(())
}

/// MG-REQ-0452.5: a missing location, or one that is a file or a link, fails with
/// `MG-0414`; no matching file is not an error.
fn missing_location_and_no_match() -> Checked {
    let fs = SimFileSystem::new();
    let missing = list_files(&fs, table(), &globs(&["*.csv"]))
        .err()
        .ok_or("expected an error")?;
    assert_eq!(missing.code(), Some("MG-0414"));
    assert!(matches!(missing, ListingError::NotADirectory { .. }));
    assert_eq!(
        missing.to_string(),
        "the location `data/exports` of table `orders` of source `exports` does not exist or \
         is not a directory"
    );
    fs.create_dir_all(Path::new("/project/data"))?;
    fs.write(Path::new(LOCATION), b"not a directory")?;
    let file = list_files(&fs, table(), &globs(&["*.csv"]))
        .err()
        .ok_or("expected an error")?;
    assert_eq!(file.code(), Some("MG-0414"));
    let empty = files(&[("orders/a.json", "{}")])?;
    let listing = list_files(&empty, table(), &globs(&["orders/*.csv", "x/*.csv"]))?;
    assert!(listing.files.is_empty());
    let report = listing.report().map(|text| text.to_string());
    assert_eq!(
        report.as_deref(),
        Some("no files match orders/*.csv, x/*.csv")
    );
    Ok(())
}

/// MG-REQ-0452.6: each `name=value` directory is a column, its name kept as the path gives
/// it (MG-REQ-0455), its value the text after the first `=`.
fn hive_columns() -> Checked {
    let pairs = |list: &[(&str, &str)]| -> Vec<(String, String)> {
        list.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    };
    assert_eq!(
        hive_partitions("events/Year=2026/month=05/x=a=b/part.parquet"),
        pairs(&[("Year", "2026"), ("month", "05"), ("x", "a=b")])
    );
    assert_eq!(hive_partitions("year=2026.parquet"), []);
    assert_eq!(
        hive_partitions("Year=1/year=2/a.parquet"),
        pairs(&[("Year", "1"), ("year", "2")])
    );
    Ok(())
}

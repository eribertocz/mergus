//! MG-REQ-0530: a DuckLake store whose folder moved, on the real DuckDB. The tests return at once
//! when the extension `ducklake` is not cached and cannot be downloaded, except in CI (`CI` set),
//! where that fails them.

#![cfg(test)]

use std::path::{Path, PathBuf};

use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Environment, Extension,
    FileSystem, PortError, SqlValue, check_place, sql,
};

use crate::scratch;

/// A connection with DuckLake, or `None` outside CI when it cannot be downloaded.
fn connection() -> Option<Box<dyn DatabaseConnection>> {
    let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap());
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    if let Err(error) = connection.load_extension(Extension::DuckLake) {
        let offline = matches!(error, PortError::ExtensionUnavailable { .. });
        assert!(offline && RealEnvironment.var("CI").is_none(), "{error}");
        return None;
    }
    Some(connection)
}

/// The catalog of the store in `folder`, by the names of the files of a store.
fn lake(folder: &Path) -> DuckLakeCatalog {
    DuckLakeCatalog {
        alias: "lake".to_owned(),
        metadata: format!("sqlite:{}", folder.join("catalog.sqlite").display()),
        data_path: folder.join("data").display().to_string(),
        encrypted: false,
        writer: None,
    }
}

/// How many rows the table `kept` of `catalog` has, attached to a new connection.
fn rows(catalog: &DuckLakeCatalog) -> Result<usize, PortError> {
    let mut connection = connection().unwrap();
    connection.attach_ducklake(catalog, &mergus_ports::DuckLakeAccess::default())?;
    let batches = connection.query_arrow(&sql!("SELECT id FROM lake.kept"), &[])?;
    Ok(batches.iter().map(|batch| batch.num_rows()).sum())
}

/// What [`check_place`] says of `catalog`.
fn checked(catalog: &DuckLakeCatalog) -> Result<(), PortError> {
    check_place(connection().unwrap().as_mut(), &RealFileSystem, catalog)
}

/// A store in the folder `before` of a new folder, whose table `kept` has a file of data and one
/// of deleted rows; `None` as [`connection`].
fn store() -> Option<(PathBuf, DuckLakeCatalog)> {
    let mut connection = connection()?;
    let home = scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-moved");
    let catalog = lake(&home.join("before"));
    RealFileSystem
        .create_dir_all(Path::new(&catalog.data_path))
        .unwrap();
    connection
        .attach_ducklake(&catalog, &mergus_ports::DuckLakeAccess::default())
        .unwrap();
    for statement in [
        sql!("CREATE TABLE lake.kept AS SELECT range AS id FROM range(1000)"),
        sql!("DELETE FROM lake.kept WHERE id < 100"),
    ] {
        connection.execute(&statement, &[]).unwrap();
    }
    Some((home, catalog))
}

/// The files of data under `folder`.
fn data(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for path in RealFileSystem.list_dir(folder).unwrap() {
        if RealFileSystem.list_dir(&path).is_ok() {
            found.extend(data(&path));
        } else {
            found.push(path);
        }
    }
    found
}

/// MG-REQ-0530.1, .2, .3: a store that moved is used in its new place, which its catalog names
/// once it is written, and one without a data file is refused and left as it is.
#[test]
fn mg_req_0530_a_store_is_used_where_it_is() {
    let Some((home, before)) = store() else {
        return;
    };
    checked(&before).unwrap();
    let after = lake(&home.join("after"));
    RealFileSystem
        .rename_dir(&home.join("before"), &home.join("after"))
        .unwrap();
    // Each file of its version is asked for: of data and of deleted rows.
    let files = data(Path::new(&after.data_path));
    assert!(files.len() >= 2, "{files:?}");
    for file in &files {
        let aside = home.join("aside");
        RealFileSystem.rename(file, &aside).unwrap();
        for error in [checked(&after), rows(&after).map(|_| ())] {
            let error = error.unwrap_err();
            let PortError::MovedWithoutData { file: lost, folder } = &error else {
                panic!("{error}");
            };
            assert_eq!(Path::new(lost), file);
            assert_eq!(folder, &after.data_path);
        }
        RealFileSystem.rename(&aside, file).unwrap();
    }
    checked(&after).unwrap();
    assert_eq!(rows(&after).unwrap(), 900);
    // The catalog names the new place: one that keeps what it remembers attaches it too.
    let named = DuckLakeCatalog {
        data_path: [after.data_path.as_str(), "/"].concat(),
        ..after.clone()
    };
    assert_eq!(rows(&named).unwrap(), 900);
    let mut alone = connection().unwrap();
    let place = SqlValue::Text(["ducklake:", after.metadata.as_str()].concat());
    alone
        .execute(&sql!("ATTACH ? AS lake (READ_ONLY)"), &[place])
        .unwrap();
    alone
        .query_arrow(&sql!("SELECT id FROM lake.kept"), &[])
        .unwrap();
}

/// MG-REQ-0530.6: a store whose place the project sets keeps the one its catalog remembers, and
/// the error names both.
#[test]
fn mg_req_0530_a_place_that_is_set_is_kept() {
    let Some((home, before)) = store() else {
        return;
    };
    let elsewhere = DuckLakeCatalog {
        data_path: home.join("other").display().to_string(),
        ..before.clone()
    };
    for error in [checked(&elsewhere), rows(&elsewhere).map(|_| ())] {
        let error = error.unwrap_err();
        let PortError::OtherDataPath { remembered, given } = &error else {
            panic!("{error}");
        };
        assert_eq!(Path::new(remembered), Path::new(&before.data_path));
        assert_eq!(Path::new(given), Path::new(&elsewhere.data_path));
        // Both are as a catalog has them, on every system.
        for place in [remembered, given] {
            assert!(place.ends_with('/') && !place.contains('\\'), "{place}");
        }
    }
    // A failure that says nothing of a place stays as it is.
    let missing = lake(&home.join("nowhere"));
    let error = checked(&missing).unwrap_err();
    assert!(!matches!(error, PortError::OtherDataPath { .. }), "{error}");
}

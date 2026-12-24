//! MG-REQ-1547: the ops database carries its `mergus_ops` version in `ops.contract`; an older
//! one is copied, then migrated in order in one transaction; a newer one is refused untouched;
//! a table of another shape is refused.

#![cfg(test)]

use crate::common;

use common::{FILES, database, settings, strings, temp_root};
use mergus_ops::migrations::{MIGRATIONS, compare, missing};
use mergus_ops::tables::CONTRACT_VERSION;
use mergus_ops::{OpsError, OpsSettings, OpsStore, ops_version};
use mergus_ports::{FileSystem, SqlText, sql};

/// Opens the ops database of `settings`, runs `sql` on it, and closes it.
fn alter(root: &std::path::Path, settings: &OpsSettings, sql: &[SqlText]) {
    let mut store = OpsStore::open(&database(root), &FILES, settings).unwrap();
    for statement in sql {
        store.connection().execute(statement, &[]).unwrap();
    }
}

#[test]
fn mg_req_1547_migrations_are_numbered_and_chained() {
    // The migrations are numbered from 1 and chain to the version of the contract.
    let mut version = MIGRATIONS[0].from;
    for (index, migration) in MIGRATIONS.iter().enumerate() {
        assert_eq!(migration.number as usize, index + 1);
        assert_eq!(migration.from, version);
        assert_eq!(
            compare(migration.from, migration.to),
            Some(std::cmp::Ordering::Less)
        );
        version = migration.to;
    }
    assert_eq!(version, CONTRACT_VERSION);
    assert_eq!(missing("db", "1.0.0").unwrap(), MIGRATIONS.to_vec());
    assert_eq!(missing("db", CONTRACT_VERSION).unwrap(), []);
}

#[test]
fn mg_req_1547_ops_schema_migrates_in_order() {
    // A database of 1.0.0 is copied, then migrated: its version and columns are 1.1.0.
    let root = temp_root("migrate");
    let settings = settings(&root);
    assert_eq!(
        ops_version(&database(&root), &FILES, &settings).unwrap(),
        None
    );
    alter(
        &root,
        &settings,
        &[
            sql!("ALTER TABLE alerts DROP COLUMN environment"),
            sql!("ALTER TABLE incidents DROP COLUMN environment"),
            sql!("UPDATE contract SET version = '1.0.0'"),
        ],
    );
    assert_eq!(
        ops_version(&database(&root), &FILES, &settings).unwrap(),
        Some("1.0.0".to_owned())
    );
    let mut store = OpsStore::open(&database(&root), &FILES, &settings).unwrap();
    assert_eq!(
        strings(&mut store, &sql!("SELECT version FROM contract")),
        ["1.1.0"]
    );
    let sql = sql!(
        "SELECT count(*) FROM information_schema.columns WHERE table_schema = 'ops' \
               AND column_name = 'environment' AND table_name IN ('alerts', 'incidents')"
    );
    assert_eq!(strings(&mut store, &sql), ["2"]);
    drop(store);
    let backup = settings.database_backup("1.0.0");
    assert!(FILES.exists(&backup).unwrap());
    let copy = OpsSettings::of_project(&root.join("copy"), None);
    FILES.create_dir_all(&copy.dir).unwrap();
    FILES
        .write(&copy.database(), &FILES.read(&backup).unwrap())
        .unwrap();
    assert_eq!(
        ops_version(&database(&root), &FILES, &copy).unwrap(),
        Some("1.0.0".to_owned())
    );
}

#[test]
fn mg_req_1547_newer_ops_database_is_refused_untouched() {
    let root = temp_root("newer");
    let settings = settings(&root);
    alter(
        &root,
        &settings,
        &[
            sql!("UPDATE contract SET version = '9.0.0'"),
            sql!("CHECKPOINT"),
        ],
    );
    let before = FILES.read(&settings.database()).unwrap();
    let error = OpsStore::open(&database(&root), &FILES, &settings)
        .err()
        .unwrap();
    assert!(
        matches!(&error, OpsError::NewerDatabase { found, .. } if found == "9.0.0"),
        "{error:?}"
    );
    assert_eq!(error.code(), Some("MG-1501"));
    assert!(error.to_string().contains("9.0.0") && error.to_string().contains(CONTRACT_VERSION));
    assert_eq!(FILES.read(&settings.database()).unwrap(), before);
    assert!(!FILES.exists(&settings.dir.join("backup")).unwrap());
}

#[test]
fn mg_req_1547_table_of_another_shape_is_refused() {
    let root = temp_root("shape");
    let shaped = settings(&root);
    alter(
        &root,
        &shaped,
        &[sql!("ALTER TABLE runs ADD COLUMN extra VARCHAR")],
    );
    let error = OpsStore::open(&database(&root), &FILES, &shaped)
        .err()
        .unwrap();
    assert!(
        matches!(&error, OpsError::Shape { table, .. } if table == "runs"),
        "{error:?}"
    );
    // A version no migration starts from is refused too.
    let root = temp_root("unknown");
    let unknown = settings(&root);
    alter(
        &root,
        &unknown,
        &[sql!("UPDATE contract SET version = '0.9.0'")],
    );
    let error = OpsStore::open(&database(&root), &FILES, &unknown)
        .err()
        .unwrap();
    assert!(
        matches!(error, OpsError::UnknownVersion { .. }),
        "{error:?}"
    );
}

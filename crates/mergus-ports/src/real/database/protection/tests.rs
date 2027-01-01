//! Tests of the protection of the real `Database` (MG-REQ-1013, MG-REQ-1052, MG-REQ-1058).
//! They never use a database server or the network.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::real::{RealDatabase, RealFileSystem};
use crate::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, Extension,
    FileSystem, LoadedExtension, PortError, PostgresSource, SqlText, SqlValue, sql,
    verified_connection,
};

/// Returns a new, empty directory for one test.
fn scratch(name: &str) -> PathBuf {
    crate::real::scratch::new_in(std::env::temp_dir(), &format!("mergus-protection-{name}"))
}

/// Returns the one text value of `sql`.
fn text(connection: &mut dyn DatabaseConnection, sql: &SqlText) -> String {
    let batches = connection.query_arrow(sql, &[]).unwrap();
    let column = arrow::array::cast::as_string_array(batches[0].column(0));
    column.value(0).to_owned()
}

/// A PostgreSQL source of `connection`.
fn source(connection: &str) -> PostgresSource {
    PostgresSource {
        alias: "erp".to_owned(),
        connection: connection.to_owned(),
        max_connections: 1,
        query_timeout: Duration::from_secs(1),
    }
}

#[test]
fn mg_req_1052_tls_required_outside_local() {
    verify_full_added();
    weaker_kept_when_local();
    weaker_refused_otherwise();
    refused_before_any_statement();
}

/// MG-REQ-1052.2 and MG-REQ-1052.1.
fn verify_full_added() {
    // MG-REQ-1052.2: a connection without `sslmode` gets `verify-full`, in its own form; a
    // given `sslrootcert` is kept and none is added (MG-REQ-1052.1).
    for (given, expected) in [
        (
            "postgresql://erp@db.example.com/erp",
            "postgresql://erp@db.example.com/erp?sslmode=verify-full",
        ),
        (
            "postgres://db.example.com/erp?sslrootcert=/ca.pem",
            "postgres://db.example.com/erp?sslrootcert=/ca.pem&sslmode=verify-full",
        ),
        (
            "host=db.example.com dbname=erp ",
            "host=db.example.com dbname=erp sslmode=verify-full",
        ),
        ("", "sslmode=verify-full"),
    ] {
        assert_eq!(verified_connection(given).unwrap(), expected, "{given}");
    }
}

/// A local connection keeps a weaker `sslmode`; `verify-full` is kept anywhere.
fn weaker_kept_when_local() {
    // `verify-full` is kept, anywhere.
    for kept in [
        "postgresql://db.example.com/erp?sslmode=verify-full",
        "host=db.example.com sslmode=verify-full",
        "host=db.example.com sslmode='verify-full'",
    ] {
        assert_eq!(verified_connection(kept).unwrap(), kept);
    }
    // A weaker `sslmode` is kept for a local connection only.
    for local in [
        "postgresql://localhost/erp?sslmode=disable",
        "postgresql://127.0.0.2:5433/erp?sslmode=require",
        "postgresql://[::1]/erp?sslmode=prefer",
        "postgresql:///erp?sslmode=disable",
        "postgresql://%2Fvar%2Frun%2Fpostgresql/erp?sslmode=disable",
        "postgresql:///erp?host=/tmp&sslmode=disable",
        "host=/var/run/postgresql sslmode=disable",
        "host=localhost,127.0.0.1 sslmode=allow",
        "hostaddr=::1 sslmode=disable",
        "dbname=erp sslmode=disable",
    ] {
        assert_eq!(verified_connection(local).unwrap(), local, "{local}");
    }
}

/// MG-REQ-1052.1: a weaker `sslmode` of a connection that is not local is refused.
fn weaker_refused_otherwise() {
    // Otherwise it is refused, with MG-1013, the connection shown without password.
    for (refused, shown, sslmode) in [
        (
            "postgresql://erp:hunter2@db.example.com/erp?sslmode=require",
            "postgresql://erp@db.example.com/erp?sslmode=require",
            "require",
        ),
        (
            "postgresql://db.example.com/erp?password=hunter2&sslmode=verify-ca",
            "postgresql://db.example.com/erp?sslmode=verify-ca",
            "verify-ca",
        ),
        (
            "host=db.example.com password='hun ter2' sslmode=disable",
            "host=db.example.com sslmode=disable",
            "disable",
        ),
        (
            "host=localhost,db.example.com sslmode=prefer",
            "host=localhost,db.example.com sslmode=prefer",
            "prefer",
        ),
        (
            "host=localhost hostaddr=10.0.0.1 sslmode=require",
            "host=localhost hostaddr=10.0.0.1 sslmode=require",
            "require",
        ),
    ] {
        let error = verified_connection(refused).unwrap_err();
        assert_eq!(
            error,
            PortError::UnverifiedTls {
                connection: shown.to_owned(),
                sslmode: sslmode.to_owned(),
            },
            "{refused}"
        );
        assert_eq!(error.code(), Some("MG-1013"));
        assert!(!error.to_string().contains("hunter2"), "{error}");
        assert!(!error.to_string().contains("hun ter2"), "{error}");
    }
}

/// The port refuses before any statement, for a source and for a catalog.
fn refused_before_any_statement() {
    // Nothing is installed, so no extension is needed.
    let user_cache = scratch("tls");
    let database = RealDatabase::new(&user_cache);
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    let insecure = "postgresql://erp:hunter2@db.example.com/erp?sslmode=require";
    let error = connection.attach_postgres(&source(insecure)).unwrap_err();
    assert_eq!(error.code(), Some("MG-1013"), "{error}");
    let catalog = DuckLakeCatalog {
        alias: "raw".to_owned(),
        metadata: format!("postgres:{insecure}"),
        data_path: user_cache.join("data").display().to_string(),
        encrypted: false,
        writer: None,
    };
    let error = connection
        .attach_ducklake(&catalog, &mergus_ports::DuckLakeAccess::default())
        .unwrap_err();
    assert_eq!(error.code(), Some("MG-1013"), "{error}");
    let error = connection
        .attach_ducklake(&catalog, &DuckLakeAccess::default())
        .unwrap_err();
    assert_eq!(error.code(), Some("MG-1013"), "{error}");
    assert!(connection.loaded_extensions().is_empty());
}

/// Where DuckDB keeps the `postgres` extension under the extension directory `dir`.
fn cached_postgres(connection: &mut dyn DatabaseConnection, dir: &Path) -> PathBuf {
    let version = text(
        connection,
        &sql!("SELECT library_version FROM pragma_version()"),
    );
    let platform = text(connection, &sql!("SELECT platform FROM pragma_platform()"));
    dir.join(version)
        .join(platform)
        .join("postgres_scanner.duckdb_extension")
}

/// A field of an extension's metadata: `text`, padded with zeros to 32 bytes.
fn field(text: &str) -> Vec<u8> {
    let mut field = text.as_bytes().to_vec();
    field.resize(32, 0);
    field
}

/// The bytes of an extension built for the bundled DuckDB, whose metadata is valid and whose
/// signature is missing: DuckDB reads eight 32-byte fields, last one first (magic value,
/// platform, DuckDB version, extension version, ABI), then a 256-byte signature, at the end
/// of the file.
fn unsigned_extension(connection: &mut dyn DatabaseConnection) -> Vec<u8> {
    let version = text(
        connection,
        &sql!("SELECT library_version FROM pragma_version()"),
    );
    let platform = text(connection, &sql!("SELECT platform FROM pragma_platform()"));
    let mut bytes = vec![0_u8; 4096];
    let fields = ["", "", "", "CPP", "v0.0.1", &version, &platform, "4"];
    for text in fields {
        bytes.extend(field(text));
    }
    bytes.extend([0_u8; 256]);
    bytes
}

#[test]
fn mg_req_1058_unverified_extension_refused() {
    let user_cache = scratch("unsigned");
    let database = RealDatabase::new(&user_cache);
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    assert_eq!(
        text(
            connection.as_mut(),
            &sql!("SELECT current_setting('allow_unsigned_extensions')::VARCHAR")
        ),
        "false"
    );
    // A cached extension whose signature is missing: DuckDB rejects it, and it is never
    // loaded unsigned.
    let cached = cached_postgres(connection.as_mut(), database.extension_dir());
    fs::create_dir_all(cached.parent().unwrap()).unwrap();
    fs::write(&cached, unsigned_extension(connection.as_mut())).unwrap();
    let error = connection.load_extension(Extension::Postgres).unwrap_err();
    let PortError::ExtensionRejected {
        extension,
        cache_dir,
        detail,
    } = &error
    else {
        panic!("{error:?}");
    };
    assert_eq!(extension, "postgres");
    assert_eq!(cache_dir, database.extension_dir());
    assert!(!detail.is_empty());
    assert_eq!(error.code(), Some("MG-1014"));
    let message = crate::said(&error);
    assert!(message.contains("delete"), "{message}");
    assert!(connection.loaded_extensions().is_empty());
    let loaded = text(
        connection.as_mut(),
        &sql!(
            "SELECT loaded::VARCHAR FROM duckdb_extensions() WHERE extension_name = 'postgres_scanner'"
        ),
    );
    assert_eq!(loaded, "false");
}

#[test]
fn mg_req_1013_source_connection_read_only() {
    let dir = scratch("read-only");
    let file = dir.join("erp.duckdb");
    let database = RealDatabase::new(&dir);
    {
        let mut writer = database
            .connect(&DatabaseLocation::File(file.clone()))
            .unwrap();
        writer
            .execute(&sql!("CREATE TABLE customers (id INTEGER)"), &[])
            .unwrap();
    }
    // A DuckDB file source is attached read-only: it is read, never written.
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    connection.attach_duckdb_file(&file).unwrap();
    assert_eq!(
        text(
            connection.as_mut(),
            &sql!("SELECT count(*)::VARCHAR FROM erp.customers")
        ),
        "0"
    );
    let write = connection.execute(
        &sql!("INSERT INTO erp.customers VALUES (?)"),
        &[SqlValue::Integer(1)],
    );
    assert!(write.is_err(), "{write:?}");
    assert!(
        text(
            connection.as_mut(),
            &sql!("SELECT readonly::VARCHAR FROM duckdb_databases() WHERE database_name = 'erp'")
        ) == "true"
    );
    postgres_attached_read_only();
}

/// A connection that records each statement and runs none.
#[derive(Default)]
struct Recording {
    statements: Vec<String>,
}

impl DatabaseConnection for Recording {
    fn execute(&mut self, sql: &SqlText, _params: &[SqlValue]) -> Result<usize, PortError> {
        self.statements.push(sql.to_string());
        Ok(0)
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        _params: &[SqlValue],
    ) -> Result<Vec<arrow::record_batch::RecordBatch>, PortError> {
        self.statements.push(sql.to_string());
        Ok(Vec::new())
    }

    fn append_arrow(
        &mut self,
        _table: &str,
        _batch: &arrow::record_batch::RecordBatch,
    ) -> Result<(), PortError> {
        Ok(())
    }

    fn attach_ducklake(
        &mut self,
        _catalog: &DuckLakeCatalog,
        _access: &mergus_ports::DuckLakeAccess,
    ) -> Result<(), PortError> {
        Ok(())
    }

    fn load_extension(&mut self, _extension: Extension) -> Result<(), PortError> {
        Ok(())
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        Vec::new()
    }
}

/// A PostgreSQL source is attached `READ_ONLY`.
fn postgres_attached_read_only() {
    let mut connection = Recording::default();
    connection
        .attach_postgres(&source("postgresql://db.example.com/erp"))
        .unwrap();
    let attach = connection.statements.last().unwrap();
    assert!(attach.starts_with("ATTACH"), "{attach}");
    assert!(attach.ends_with("READ_ONLY)"), "{attach}");
}

/// Whether `dir` holds a file, at any depth.
fn holds_a_file(dir: &Path) -> bool {
    fs::read_dir(dir).unwrap().any(|entry| {
        let path = entry.unwrap().path();
        path.is_file() || (path.is_dir() && holds_a_file(&path))
    })
}

/// MG-REQ-1053.2 on the real ports: a private directory has mode `0700`, also when it was
/// there before, and DuckDB spills into the directory it is given.
#[test]
fn mg_req_1053_private_dir_and_spilling() {
    let root = scratch("spill");
    let dir = root.join("runs").join("run1");
    RealFileSystem.create_private_dir(&dir).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        RealFileSystem.create_private_dir(&dir).unwrap();
        assert_eq!(mode(&dir), 0o700);
    }
    let database = RealDatabase::new(&root.join("cache"))
        .spilling_to(&dir)
        .unwrap();
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    for sql in [
        sql!("SET memory_limit = '64MB'"),
        sql!("SET threads = 1"),
        sql!("CREATE TABLE big AS SELECT range AS i, md5(range::VARCHAR) AS h FROM range(3000000)"),
    ] {
        connection.execute(&sql, &[]).unwrap();
    }
    let sorted = text(
        connection.as_mut(),
        &sql!("SELECT max(h)::VARCHAR FROM (SELECT h FROM big ORDER BY h)"),
    );
    assert!(!sorted.is_empty());
    assert!(holds_a_file(&dir), "DuckDB spilled into the directory");
}

//! The store of a project as a port sees it: its catalog, the codes of its failures and what is told
//! of its connection (MG-REQ-0532, MG-REQ-1002).

use mergus_ports::{DuckLakeCatalog, PortError, is_local, quote_qualified, without_credentials};

/// A catalog whose metadata is `metadata`.
fn catalog(metadata: &str) -> DuckLakeCatalog {
    DuckLakeCatalog {
        alias: "store".to_owned(),
        metadata: metadata.to_owned(),
        data_path: "/data/".to_owned(),
        encrypted: false,
        writer: None,
    }
}

#[test]
fn mg_req_0532_3_a_catalog_is_in_a_schema_or_in_a_file() {
    let served = catalog("postgres:host=db password=hunter2");
    assert_eq!(served.postgres(), Some("host=db password=hunter2"));
    assert_eq!((served.sqlite(), served.schema()), (None, "warehouse"));
    let tables = ["__ducklake_metadata_store", "warehouse"];
    assert_eq!(served.tables(), quote_qualified(&tables));
    let kept = catalog("sqlite:/work/catalog.sqlite");
    assert_eq!(kept.sqlite(), Some("/work/catalog.sqlite"));
    assert_eq!((kept.postgres(), kept.schema()), (None, "main"));
    let shown = format!("{served:?}");
    assert!(
        shown.contains("/data/") && shown.contains("hidden"),
        "{shown}"
    );
    assert!(!shown.contains("hunter2"), "{shown}");
}

#[test]
fn mg_req_0532_4_a_failure_of_the_store_has_its_code() {
    let other = PortError::OtherEncryption {
        catalog: "store".to_owned(),
        encrypted: true,
    };
    assert_eq!(other.code(), Some("MG-0512"));
    let detail = "another writer".to_owned();
    assert_eq!(PortError::Contended { detail }.code(), Some("MG-0515"));
}

#[test]
fn mg_req_1002_a_connection_is_told_by_its_place() {
    for (connection, told) in [
        (
            "host=db port=5433 dbname=lake user=ana password=hunter2",
            "host=db port=5433 dbname=lake",
        ),
        (
            "postgresql://ana:hunter2@db:5433/lake",
            "host=db port=5433 dbname=lake",
        ),
        ("hostaddr=10.0.0.1 password=hunter2", "hostaddr=10.0.0.1"),
        ("host=db hostaddr=10.0.0.1", "host=db"),
        ("host=db dbname='two words'", "host=db dbname='two words'"),
        (r"host=db dbname='it\'s'", r"host=db dbname='it\'s'"),
        ("user=ana password=hunter2", ""),
    ] {
        assert_eq!(without_credentials(connection), told, "{connection}");
    }
}

/// MG-REQ-1052.2: only a server of this computer needs no TLS.
#[test]
fn mg_req_1052_2_a_server_of_this_computer_is_local() {
    for connection in ["host=localhost user=ana", "postgresql://127.0.0.1/lake"] {
        assert!(is_local(connection), "{connection}");
    }
    for connection in ["host=db user=ana", "postgresql://db/lake"] {
        assert!(!is_local(connection), "{connection}");
    }
}

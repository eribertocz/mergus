//! What is said of a catalog or a source that a segment cannot attach.

use mergus_contracts::{Text, text};
use mergus_ports::{Message, Operation, Place, PortError, PortName};

#[test]
fn mg_req_0153_a_catalog_that_refuses_access_says_so() {
    let place = Place::new(PortName::FileSystem, Operation::Open, "/gold.db");
    let error = super::attach::not_attached(
        Text::verbatim("gold"),
        &PortError::AccessDenied(place.because("")),
    );
    assert!(error.to_string().contains("access to it was denied"));
    assert_eq!(error.code(), Some("MG-0107"));
}

#[test]
fn mg_req_0153_a_source_that_is_not_attached_says_why_without_its_connection() {
    let place = Place::new(PortName::Database, Operation::Open, "host=erp password=x");
    let unavailable = PortError::ExtensionUnavailable {
        extension: "ducklake".to_owned(),
        host: "extensions.duckdb.org".to_owned(),
        cache_dir: "/cache".into(),
    };
    let other = PortError::OtherEncryption {
        encrypted: false,
        catalog: "host=erp password=x".to_owned(),
    };
    for (error, expected) in [
        (PortError::NotFound(place), text!("engine-duckdb-not-found")),
        (unavailable, text!("engine-duckdb-no-extension")),
        (other, text!("engine-duckdb-other-encryption")),
        (
            PortError::Failed(Message::said("host=erp password=x")),
            text!("engine-duckdb-connection-failed"),
        ),
    ] {
        assert_eq!(super::attach::reason(&error), expected);
    }
}

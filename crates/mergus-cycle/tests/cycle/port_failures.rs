//! MG-REQ-0153: an error that carries a port failure keeps the code of its kind.

use mergus_adapter::AdapterError;
use mergus_engine_duckdb::EngineError;
use mergus_engine_polars::PolarsError;
use mergus_load::RawError;
use mergus_ports::{Operation, Place, PortError, PortName};
use mergus_publish::TargetError;
use mergus_source::{ExtractError, FileReadError, ListingError};

#[test]
fn mg_req_0153_port_failures_keep_their_code_in_the_errors_of_a_step() {
    let place = || Place::new(PortName::FileSystem, Operation::Read, "/data/orders.csv");
    let failures = [
        (
            PortError::AccessDenied(place().because("denied")),
            "MG-0107",
        ),
        (PortError::NotFound(place()), "MG-0108"),
        (
            PortError::Undecodable(place().because("no footer")),
            "MG-0109",
        ),
        (PortError::StorageFull(place().because("full")), "MG-0106"),
    ];
    for (failure, code) in failures {
        assert_eq!(ListingError::Port(failure.clone()).code(), Some(code));
        assert_eq!(FileReadError::Port(failure.clone()).code(), Some(code));
        assert_eq!(ExtractError::Port(failure.clone()).code(), Some(code));
        assert_eq!(PolarsError::Port(failure.clone()).code(), Some(code));
        assert_eq!(TargetError::Port(failure.clone()).code(), Some(code));
        let registry = AdapterError::Storage(Box::new(failure.clone()));
        assert_eq!(RawError::Registry(registry).code(), Some(code));
        let boundary = EngineError::Boundary {
            path: "/work/result.arrow".to_owned(),
            source: failure,
        };
        assert_eq!(boundary.code(), Some(code));
    }
    // MG-REQ-0153.3: a failure of no kind has none.
    let other = place().failed("it is a directory");
    assert_eq!(FileReadError::Port(other.clone()).code(), None);
    assert_eq!(TargetError::Port(other.clone()).code(), None);
    let registry = AdapterError::Storage(Box::new(other));
    assert_eq!(RawError::Registry(registry).code(), None);
}

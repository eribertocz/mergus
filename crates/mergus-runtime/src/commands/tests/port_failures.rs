//! MG-REQ-0153: a port failure no rule gives a code ends a command with the code of its kind,
//! and one of no kind with `MG-1304`.

use mergus_contracts::Text;
use mergus_ports::{Operation, Place, PortError, PortName};

use crate::commands::catalog;
use crate::commands::python::failed;

fn place() -> Place {
    Place::new(PortName::FileSystem, Operation::Read, "/data/orders.arrow")
}

#[test]
fn mg_req_0153_a_command_ends_with_the_code_of_the_kind() {
    let errors = [
        (
            PortError::Unreachable(place().because("refused")),
            "MG-0104",
            3,
        ),
        (
            PortError::TimedOut {
                place: place(),
                after: None,
            },
            "MG-0105",
            3,
        ),
        (
            PortError::StorageFull(place().because("full")),
            "MG-0106",
            3,
        ),
        (
            PortError::AccessDenied(place().because("denied")),
            "MG-0107",
            6,
        ),
        (PortError::NotFound(place()), "MG-0108", 1),
        (
            PortError::Undecodable(place().because("no footer")),
            "MG-0109",
            1,
        ),
    ];
    for (error, code, exit) in errors {
        let shown = failed(error.clone());
        assert_eq!(shown.code(), code);
        assert_eq!(catalog::entry(code).unwrap().exit_code, exit);
        assert_eq!(shown.to_string(), error.text::<Text, _>().to_string());
        for part in ["the file system", "read", "/data/orders.arrow"] {
            assert!(shown.to_string().contains(part), "{shown}");
        }
    }
    let other = failed(place().failed("it is a directory"));
    assert_eq!(other.code(), "MG-1304");
    assert!(other.to_string().contains("/data/orders.arrow"), "{other}");
}

//! What a store in a real PostgreSQL refuses, without telling its connection (MG-REQ-0145,
//! MG-REQ-1002): [`mergus`] looks for its password in all that is printed.

use mergus_ports::FileSystem as _;
use mergus_ports::real::RealFileSystem;

use super::store::{PASSWORD, THERE, database, done, in_postgresql, mergus, project, psql};

/// MG-REQ-1052: a connection that would show the password on the network is refused.
#[test]
fn mg_req_0532_3_a_store_without_its_secret_or_tls_is_refused() {
    let root = project("store-secret");
    if database(&root, "mergus_e2e_secret").is_none() {
        return;
    }
    in_postgresql(&root, "sales", &root.with_file_name("data"));
    let nobody = format!("host=localhost port=1 user=me password={PASSWORD} dbname=lake");
    let network = format!("host=192.0.2.1 user=me password={PASSWORD} dbname=lake");
    for (lake, expected) in [
        (String::new(), "MG-1003"),
        (network + " sslmode=disable", "MG-1013"),
        (nobody.clone() + " sslmode=disable", "MG-0506"),
        (nobody, "MG-0506"),
    ] {
        let (code, printed) = mergus(&root, &lake, &["run", "--json"]);
        assert_ne!(code, Some(0), "{printed}");
        assert!(printed.contains(expected), "{printed}");
        assert!(!printed.contains("user=me"), "{printed}");
        assert!(
            !RealFileSystem
                .exists(&root.with_file_name("data").join("raw"))
                .unwrap()
        );
    }
}

/// The server takes the connection of the lock of a run and refuses the next one, the one that
/// opens the store.
#[test]
fn mg_req_1002_a_server_that_refuses_after_the_lock_tells_no_connection() {
    let root = project("store-limited");
    let Some(lake) = database(&root, "mergus_e2e_limited") else {
        return;
    };
    let lake = lake.as_str();
    in_postgresql(&root, "sales", &root.with_file_name("data"));
    for statement in [
        "DROP ROLE IF EXISTS mergus_limited",
        "CREATE ROLE mergus_limited LOGIN PASSWORD 'other' CONNECTION LIMIT 1",
        "GRANT CREATE ON DATABASE mergus_e2e_limited TO mergus_limited",
    ] {
        psql(&root, lake, statement);
    }
    let limited = format!("{lake} user=mergus_limited");
    let (code, printed) = mergus(&root, &limited, &["run", "--json"]);
    assert!(
        printed.contains("PostgreSQL did not open the store"),
        "{printed}"
    );
    assert_eq!(code, Some(1), "{printed}");
    assert!(!printed.contains("mergus_limited"), "{printed}");
    for statement in ["DROP OWNED BY mergus_limited", "DROP ROLE mergus_limited"] {
        psql(&root, lake, statement);
    }
}

/// MG-REQ-0535.1 and MG-REQ-0018.3: a schema of the company that has no table, but has a function,
/// is not empty, and nothing of it is deleted.
#[test]
fn mg_req_0535_1_a_schema_with_a_function_is_not_empty() {
    let root = project("store-function");
    let Some(lake) = database(&root, "mergus_e2e_function") else {
        return;
    };
    let lake = lake.as_str();
    done(&root, lake, &["run"]);
    for statement in [
        "CREATE SCHEMA operations",
        "CREATE FUNCTION operations.of_a_person() RETURNS int LANGUAGE sql AS 'SELECT 7'",
    ] {
        psql(&root, lake, statement);
    }
    for end in ["--dry-run", "--yes"] {
        let (code, printed) = mergus(&root, lake, &[&THERE[..], &[end]].concat());
        assert_eq!(code, Some(1), "{printed}");
        assert!(printed.contains("MG-0516"), "{printed}");
    }
    assert_eq!(psql(&root, lake, "SELECT operations.of_a_person()"), "7");
    // An empty one is no obstacle.
    psql(&root, lake, "DROP FUNCTION operations.of_a_person()");
    done(&root, lake, &[&THERE[..], &["--yes"]].concat());
}

//! The key of the pseudonyms of sampled rows (MG-REQ-1033.4).

use std::path::Path;

use mergus_cycle::{ReadPorts, read_project};
use mergus_security::{PII_KEY_DEV, SecretRef};
use mergus_sim::SimEnvironment;

use super::{ROOT, on_a_project, project};
use crate::commands::ports::Ports;

/// MG-REQ-1033.4: the pseudonyms of the failing rows a run of `dev-ana` samples have the key of
/// its raw, resolved only when a source has decisions.
#[test]
fn mg_req_1033_4_a_dev_publication_samples_with_the_dev_key() {
    let found = |pii: &str| {
        let source = format!(
            "kind = \"database\"\nconnection = {{ secret = \"erp\" }}\n[tables.orders]\n{pii}"
        );
        let toml = "name = \"sales\"\n[environments.dev-ana]\n";
        let files = project(&[
            ("code/project.toml", toml),
            ("code/sources/erp.toml", &source),
        ]);
        let variable = SecretRef::from_name(PII_KEY_DEV).unwrap().variable();
        let key = [(variable.as_str(), "fedcba9876543210fedcba9876543210")];
        let mut resolved = false;
        on_a_project(|machine, call, _| {
            let machine = crate::Ports {
                environment: &SimEnvironment::new(key, None),
                files: &files,
                ..*machine
            };
            let ports = &Ports::new(&machine, call).on_environment("dev-ana");
            let read_ports = ReadPorts {
                files: ports.files,
                parser: ports.sql_parser,
                python: None,
                database: ports.database,
            };
            let read = read_project(&read_ports, Path::new(ROOT)).unwrap();
            resolved = ports.cycle().pii_key(&read).is_some();
        });
        resolved
    };
    assert!(found("[pii]\n\"orders.email\" = \"pseudonymize\"\n"));
    assert!(!found(""));
}

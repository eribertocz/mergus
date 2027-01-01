//! MG-REQ-0538.1: `mergus validate` says each thing that `code/project.toml` names of a store and that it
//! cannot have, as any other problem of stage 1.

use std::path::Path;

use mergus_ports::{Disk, FileSystem as _};

use super::{mergus, project};

#[test]
fn mg_req_0538_validate_says_a_store_without_the_place_of_its_data() {
    let toml = "name = \"sales\"\n[warehouse]\ncatalog = { secret = \"pg\" }\n";
    let files = project(&[("code/project.toml", toml)]);
    let outcome = mergus(&files, &["validate", "--json"]);
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    let diagnostics = outcome.of("diagnostic");
    assert_eq!(diagnostics.len(), 1, "{outcome:?}");
    let error = &diagnostics[0];
    assert_eq!(error["severity"], "error");
    assert_eq!(error["location"]["file"], "code/project.toml");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("`warehouse.data`"), "{message}");
    assert_eq!(outcome.of("run_finished")[0]["status"], "failed");

    let elsewhere = "name = \"sales\"\n[warehouse]\nlocation = \"lake\"\n";
    let files = project(&[("code/project.toml", elsewhere)]);
    let outcome = mergus(&files, &["validate", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
}

/// A project whose parts are all under the folder that `mounted` gives each its own of.
fn elsewhere(mounted: &str) -> String {
    format!(
        "name = \"sales\"\n[warehouse]\nlocation = \"{mounted}/store\"\ndata = \"{mounted}/data\"\n\
         [files]\nlocation = \"{mounted}/files\"\n"
    )
}

/// The disk of a folder of the network.
fn network(kind: &str) -> Disk {
    Disk {
        network: Some(kind.to_owned()),
        encrypted: None,
        ..Disk::default()
    }
}

/// MG-REQ-0528 and MG-REQ-0532.2: `validate` and `doctor` warn of data and files on the network and
/// go on; a catalog in SQLite there is refused.
#[test]
fn mg_req_0528_network_folder_warned() {
    let files = project(&[("code/project.toml", &elsewhere("/mnt/company"))]);
    for folder in ["data", "files"] {
        files.set_disk(&Path::new("/mnt/company").join(folder), network("nfs4"));
    }
    for command in ["validate", "doctor"] {
        let outcome = mergus(&files, &[command, "--json"]);
        assert_eq!(outcome.exit, 0, "{outcome:?}");
        let told = outcome.of("diagnostic");
        let network: Vec<_> = told.iter().filter(|one| one["code"] == "MG-0510").collect();
        assert_eq!(network.len(), 2, "{command}: {told:?}");
        for (one, key) in network.iter().zip(["warehouse.data", "files.location"]) {
            assert_eq!(one["severity"], "warning");
            let message = one["message"].as_str().unwrap();
            assert!(
                message.contains(key) && message.contains("nfs4"),
                "{message}"
            );
        }
    }

    files.set_disk(Path::new("/mnt/company/store"), network("cifs"));
    for command in ["validate", "doctor", "run"] {
        let outcome = mergus(&files, &[command, "--json"]);
        assert_eq!(outcome.exit, 1, "{outcome:?}");
        let told = outcome.of("diagnostic");
        let refused = told.iter().find(|one| one["code"] == "MG-0511");
        let refused = refused.unwrap_or_else(|| panic!("{command}: {told:?}"));
        assert_eq!(refused["severity"], "error");
    }
    // Nothing was written there.
    assert!(!files.exists(Path::new("/mnt/company/store")).unwrap());

    // With the catalog in PostgreSQL no file of it is in that folder.
    let server =
        elsewhere("/mnt/company").replace("data =", "catalog = { secret = \"pg\" }\ndata =");
    let path = Path::new(super::ROOT).join("code/project.toml");
    files.write(&path, server.as_bytes()).unwrap();
    let outcome = mergus(&files, &["validate", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
}

/// MG-REQ-0543.4: `doctor` names each part that only the disk protects when it is not encrypted,
/// or when it cannot be told; encrypted data is not one.
#[test]
fn mg_req_0543_4_doctor_names_the_disks_that_are_not_encrypted() {
    let named = |encrypted: bool, disk: Option<bool>| {
        let toml = elsewhere("/mnt/company")
            .replace("[files]", &format!("encrypted = {encrypted}\n[files]"));
        let files = project(&[("code/project.toml", &toml)]);
        for folder in ["store", "data", "files"] {
            let disk = Disk {
                network: None,
                encrypted: disk,
                ..Disk::default()
            };
            files.set_disk(&Path::new("/mnt/company").join(folder), disk);
        }
        let outcome = mergus(&files, &["doctor"]);
        assert_eq!(outcome.exit, 0, "{outcome:?}");
        ["warehouse.location", "warehouse.data", "files.location"]
            .map(|key| outcome.stdout.contains(&format!("disk of {key} encrypted")))
    };
    assert_eq!(named(false, Some(true)), [false; 3]);
    assert_eq!(named(false, Some(false)), [true; 3]);
    assert_eq!(named(false, None), [true; 3]);
    assert_eq!(named(true, None), [true, false, true]);
}

//! Where the parts of a project may be (MG-REQ-0538.4, MG-REQ-0532.2, MG-REQ-0528), and what is
//! told of their disks (MG-REQ-0543.4).

use std::path::{MAIN_SEPARATOR_STR, Path, PathBuf};

use mergus_cycle::{CyclePorts, check_places, check_stores, disks_to_tell};
use mergus_ports::{Disk, FileSystem};
use mergus_project::{Configuration, read_configuration};
use mergus_sim::SimFileSystem;

use super::Machine;

const ROOT: &str = "/work/shop";

/// The folder of the network.
const SHARE: &str = "/share";

/// Simulated files with a project whose `project.toml` ends with `text`.
fn project(text: &str) -> (SimFileSystem, Configuration) {
    let files = SimFileSystem::new();
    let toml = Path::new(ROOT).join("code/project.toml");
    let text = format!("name = \"shop\"\n{text}");
    files.create_dir_all(toml.parent().unwrap()).unwrap();
    files.write(&toml, text.as_bytes()).unwrap();
    let network = Some("nfs4".to_owned());
    let disk = Disk {
        network,
        encrypted: None,
        ..Disk::default()
    };
    files.set_disk(Path::new(SHARE), disk);
    let configuration = read_configuration(&files, Path::new(ROOT)).unwrap();
    (files, configuration)
}

/// The code of each problem of a project, whether it only warns, and its message with its hint.
fn problems(files: &SimFileSystem, configuration: &Configuration) -> Vec<(String, bool, String)> {
    let found = check_places(files, Path::new(ROOT), configuration);
    let told = found.into_iter().map(|it| {
        let hint = it.hint.map_or_else(String::new, |hint| hint.to_string());
        (
            it.code.to_string(),
            it.warning,
            format!("{} {hint}", it.message),
        )
    });
    told.collect()
}

#[test]
fn mg_req_0538_4_a_part_is_not_in_the_code_nor_where_a_file_is() {
    let (files, configuration) = project("");
    assert_eq!(problems(&files, &configuration), []);
    for (text, key) in [
        (
            "[warehouse]\nlocation = \"code/store\"\n",
            "warehouse.location",
        ),
        ("[warehouse]\ndata = \"./code/data\"\n", "warehouse.data"),
        ("[files]\nlocation = \"code\"\n", "files.location"),
    ] {
        let (files, configuration) = project(text);
        let problems = problems(&files, &configuration);
        let named = |(code, warning, told): &(String, bool, String)| {
            code == "MG-0514" && !warning && told.contains(key)
        };
        assert!(problems.iter().any(named), "{problems:?}");
    }
    let (files, configuration) = project("[files]\nlocation = \"/notes/files\"\n");
    files.create_dir_all(Path::new("/")).unwrap();
    files.write(Path::new("/notes"), b"a file").unwrap();
    let [(code, warning, told)] = problems(&files, &configuration).try_into().unwrap();
    assert_eq!((code.as_str(), warning), ("MG-0514", false));
    let file = ["", "notes"].join(MAIN_SEPARATOR_STR);
    assert!(
        told.contains("files.location") && told.contains(&file),
        "{told}"
    );
}

/// MG-REQ-0532.2 and MG-REQ-0528: a catalog in SQLite is refused in a folder of the network; data
/// and files there are only warned of.
#[test]
fn mg_req_0532_2_only_a_catalog_in_sqlite_is_refused_in_the_network() {
    let (files, configuration) = project(
        "[warehouse]\nlocation = \"/share/store\"\ndata = \"/share/data\"\n\
         [files]\nlocation = \"/share/files\"\n",
    );
    let found = problems(&files, &configuration);
    let codes: Vec<_> = found
        .iter()
        .map(|(code, warning, _)| (code.as_str(), *warning))
        .collect();
    let expected = [("MG-0511", false), ("MG-0510", true), ("MG-0510", true)];
    assert_eq!(codes, expected);
    for ((_, _, told), place) in found.iter().zip(["store", "data", "files"]) {
        let place = ["", "share", place].join(MAIN_SEPARATOR_STR);
        assert!(told.contains(&place) && told.contains("nfs4"), "{told}");
    }
    let (files, configuration) = project(
        "[warehouse]\ncatalog = { secret = \"lake\" }\nlocation = \"/share/store\"\n\
         data = \"/data\"\n",
    );
    assert_eq!(problems(&files, &configuration), []);
}

/// MG-REQ-0538.4: the place says whose it is, outside the folder of the project alone.
#[test]
fn mg_req_0538_4_a_place_of_another_project_is_refused() {
    let own = |folder: &str, name: &str| {
        let (files, configuration) = project(&format!("[files]\nlocation = \"{folder}\"\n"));
        let folder = Path::new(ROOT).join(folder);
        files.create_dir_all(&folder).unwrap();
        let marker = format!("{{\"project\": \"{name}\"}}");
        let file = folder.join("mergus-project.json");
        files.write(&file, marker.as_bytes()).unwrap();
        problems(&files, &configuration)
    };
    assert_eq!(own("/company/files", "shop"), []);
    assert_eq!(own("files", "tills"), []);
    let [(code, warning, told)] = own("/company/files", "tills").try_into().unwrap();
    assert_eq!((code.as_str(), warning), ("MG-0513", false));
    assert!(told.contains("tills") && told.contains("shop"), "{told}");
}

/// MG-REQ-0543.4: only the disk protects a catalog in SQLite, data that is not encrypted and files.
#[test]
fn mg_req_0543_4_each_disk_that_is_not_encrypted_is_told() {
    let told = |text: &str, encrypted: Option<bool>| {
        let (files, configuration) = project(text);
        let network = None;
        files.set_disk(
            Path::new(ROOT),
            Disk {
                network,
                encrypted,
                ..Disk::default()
            },
        );
        disks_to_tell(&files, Path::new(ROOT), &configuration)
    };
    let every = ["warehouse.location", "warehouse.data", "files.location"];
    assert_eq!(told("", Some(true)), []);
    for encrypted in [None, Some(false)] {
        assert_eq!(told("", encrypted), every.map(|key| (key, encrypted)));
        let text = "[warehouse]\nencrypted = true\n";
        assert_eq!(
            told(text, encrypted),
            [every[0], every[2]].map(|key| (key, encrypted))
        );
        let text = "[warehouse]\ncatalog = { secret = \"lake\" }\ndata = \"data\"\n";
        assert_eq!(
            told(text, encrypted),
            [every[1], every[2]].map(|key| (key, encrypted))
        );
    }
}

impl Machine {
    /// Whether each of `places` of its directory is there.
    fn there(&self, places: &[&str]) -> Vec<bool> {
        let exists = |place: &&str| self.files.exists(&self.directory.join(place)).unwrap();
        places.iter().map(exists).collect()
    }
}

/// MG-REQ-0538.2 and MG-REQ-0538.4: a run makes the place of the store, says whose the ones outside
/// are, and leaves the optional ones of the project alone.
#[test]
fn mg_req_0538_4_a_run_says_whose_its_places_are() {
    let text = "name = \"shop\"\n[warehouse]\ndata = \"<directory>/data\"\n";
    let machine = Machine::new(&[("code/project.toml", text)]);
    assert_eq!(machine.refused(), []);
    let places = ["shop/warehouse", "shop/files", "data/mergus-project.json"];
    assert_eq!(machine.there(&places), [true, false, true]);
    // The folder of the project says nothing of itself.
    let own = "shop/warehouse/mergus-project.json";
    assert_eq!(machine.there(&[own]), [false]);
    let marker = machine.directory.join("data/mergus-project.json");
    let said = machine.files.read(&marker).unwrap();
    assert_eq!(said, b"{\"project\":\"shop\"}");
    // A second run finds it said.
    assert_eq!(machine.refused(), []);
    let left = ["shop/warehouse/.mergus-probe", "data/.mergus-probe"];
    assert_eq!(machine.there(&left), [false, false]);

    machine
        .files
        .write(&marker, b"{\"project\":\"tills\"}")
        .unwrap();
    let [(code, told)] = machine.refused().try_into().unwrap();
    assert_eq!(code, "MG-0513");
    assert!(told.contains("tills"), "{told}");
}

/// MG-REQ-0538.4: where Mergus cannot write, the key of the place is said.
#[test]
fn mg_req_0538_4_a_place_that_takes_no_file_is_refused() {
    let text = "name = \"shop\"\n[files]\nlocation = \"<directory>/files\"\n";
    let machine = Machine::new(&[("code/project.toml", text)]);
    // A folder where the file of a probe or of a name would be.
    let blocked = |place: PathBuf| machine.files.create_dir_all(&place).unwrap();
    blocked(machine.directory.join("files/mergus-project.json"));
    let [(code, told)] = machine.refused().try_into().unwrap();
    assert_eq!(code, "MG-0514");
    assert!(told.contains("files.location"), "{told}");
    blocked(machine.root().join("warehouse/.mergus-probe"));
    let keys = machine.refused();
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert!(keys[0].1.contains("warehouse.location"), "{keys:?}");
}

/// MG-REQ-0528 and MG-REQ-0538.4: files in a folder of the network, which only warn, stop no run.
#[test]
fn mg_req_0538_4_a_warning_of_a_place_stops_no_run() {
    let text = "name = \"shop\"\n[files]\nlocation = \"/share/files\"\n";
    let machine = Machine::new(&[("code/project.toml", text)]);
    let (files, configuration) = project("[files]\nlocation = \"/share/files\"\n");
    assert_eq!(problems(&files, &configuration)[0].0, "MG-0510");
    let ports = CyclePorts {
        files: &files,
        ..machine.ports()
    };
    let found = check_stores(&ports, &machine.database, &machine.view().unwrap());
    assert!(found.is_empty(), "{found:?}");
    // On Windows it is on the disk of the project.
    let marker = Path::new("/share/files/mergus-project.json");
    let marker = machine.root().join(marker);
    assert!(files.exists(&marker).unwrap());
}

/// MG-REQ-0538.4: the place of the store says whose it is in its catalog, and not in a file.
#[test]
fn mg_req_0538_4_a_store_outside_the_project_has_no_file_of_a_name() {
    let text = "name = \"shop\"\n[warehouse]\nlocation = \"<directory>/store\"\n";
    let machine = Machine::new(&[("code/project.toml", text)]);
    assert_eq!(machine.refused(), []);
    let places = ["store", "store/mergus-project.json", "store/.mergus-probe"];
    assert_eq!(machine.there(&places), [true, false, false]);
}

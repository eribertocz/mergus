//! The stores of a project whose folders moved, checked before a run writes (MG-REQ-0530).

use mergus_cycle::check_stores;
use mergus_ports::{Database as _, DatabaseLocation, DuckLakeCatalog, FileSystem as _, sql};

use super::Machine;

/// A project whose raw, gold and `prod` gold are beside it, seen from `staging`.
const SHOP: [(&str, &str); 1] = [(
    "project.toml",
    "name = \"shop\"\n[raw]\nprofile = \"local\"\nlocation = \"<directory>/raw\"\n\
     [gold]\nprofile = \"local\"\nlocation = \"<directory>/gold\"\n\
     [ops]\nprofile = \"local\"\nlocation = \"<directory>/ops\"\n\
     [environments.staging]\n\
     gold = { profile = \"local\", location = \"<directory>/staging\" }\n",
)];

impl Machine {
    /// Writes a store with one table to the folder `made`, then moves it to `today`.
    fn moved_store(&self, made: &str, today: &str) {
        let folder = self.directory.join(made);
        let data = folder.join("data");
        self.files.create_dir_all(&data).unwrap();
        let lake = DuckLakeCatalog {
            alias: "lake".to_owned(),
            metadata: folder.join("catalog.ducklake").display().to_string(),
            data_path: data.display().to_string(),
        };
        let mut session = self.database.connect(&DatabaseLocation::InMemory).unwrap();
        session.attach_ducklake(&lake).unwrap();
        let table = sql!("CREATE TABLE lake.kept AS SELECT range AS id FROM range(1000)");
        session.execute(&table, &[]).unwrap();
        drop(session);
        let today = self.directory.join(today);
        self.files.rename_dir(&folder, &today).unwrap();
    }

    /// The code and the message of each store that is refused, with its hint.
    fn refused(&self) -> Vec<(String, String)> {
        let found = check_stores(&self.files, &self.database, &self.view().unwrap());
        let found = found.into_iter();
        found
            .map(|it| {
                (
                    it.code.to_string(),
                    format!("{} {}", it.message, it.hint.unwrap()).replace('\\', "/"),
                )
            })
            .collect()
    }
}

/// MG-REQ-0530.2, .3: a store that moved whole is used, and each one that lacks a data file is
/// refused by its zone, with the gold of `prod` that the environment reads.
#[test]
fn mg_req_0530_each_store_without_its_data_is_refused() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    machine.env = "staging";
    // Nothing is published yet.
    assert_eq!(machine.refused(), []);
    let stores = ["raw", "staging", "ops", "gold"];
    for store in stores {
        machine.moved_store(&["old-", store].concat(), store);
    }
    assert_eq!(machine.refused(), []);
    for store in stores {
        let data = machine.directory.join(store).join("data");
        machine.files.remove_dir_all(&data).unwrap();
    }
    let refused = machine.refused();
    assert_eq!(refused.len(), stores.len(), "{refused:?}");
    for ((code, text), (store, zone)) in refused.iter().zip([
        ("raw", "raw"),
        ("staging", "gold"),
        ("ops", "ops"),
        ("gold", "gold"),
    ]) {
        assert_eq!(code, "MG-0108", "{text}");
        for said in [
            format!("the {zone} store"),
            "Bring the whole folder".to_owned(),
            machine
                .directory
                .join(store)
                .display()
                .to_string()
                .replace('\\', "/"),
        ] {
            assert!(text.contains(&said), "{said}: {text}");
        }
    }
}

/// MG-REQ-0530.6: a store whose `data_path` the project sets is refused by the code of its zone
/// when its catalog remembers another place, which the hint names.
#[test]
fn mg_req_0530_a_store_set_elsewhere_is_refused() {
    let set = SHOP[0].1.replace(
        "[environments",
        "data_path = \"<directory>/other\"\n[environments",
    );
    let set = set.replace(
        "/gold\"\n[ops]",
        "/gold\"\ndata_path = \"<directory>/other\"\n[ops]",
    );
    let machine = Machine::new(&[("project.toml", &set)]);
    if !machine.has_ducklake() {
        return;
    }
    for store in ["ops", "gold"] {
        machine.moved_store(&["old-", store].concat(), store);
    }
    let mut refused = machine.refused();
    refused.sort();
    let codes: Vec<&str> = refused.iter().map(|(code, _)| code.as_str()).collect();
    assert_eq!(codes, ["MG-0506", "MG-0902"], "{refused:?}");
    for ((_, text), store) in refused.iter().zip(["ops", "gold"]) {
        let old = ["old-", store].concat();
        assert!(
            text.contains(&old) && text.contains("Put the data"),
            "{text}"
        );
    }
}

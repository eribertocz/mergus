//! The stores of a project whose folders moved, checked before a run writes (MG-REQ-0530).

use mergus_adapter_ducklake::STORE;
use mergus_cycle::{check_stores, stores};
use mergus_ports::{Database as _, DatabaseLocation, DuckLakeCatalog, FileSystem as _, sql};

use super::Machine;

/// A project whose store and that of `staging` are beside it.
const SHOP: [(&str, &str); 1] = [(
    "code/project.toml",
    "name = \"shop\"\n[warehouse]\nlocation = \"<directory>/prod\"\n\
     [environments.staging]\n\
     warehouse = { location = \"<directory>/staging\" }\n",
)];

impl Machine {
    /// Writes a store with one table to the folder `made`, then moves it to `today`.
    fn moved_store(&self, made: &str, today: &str) {
        let folder = self.directory.join(made);
        let data = folder.join("data");
        self.files.create_dir_all(&data).unwrap();
        let lake = DuckLakeCatalog {
            alias: STORE.to_owned(),
            metadata: format!("sqlite:{}", folder.join("catalog.sqlite").display()),
            data_path: format!("{}/", data.display()),
            encrypted: false,
            writer: None,
        };
        let mut session = self.database.connect(&DatabaseLocation::InMemory).unwrap();
        session
            .attach_ducklake(&lake, &mergus_ports::DuckLakeAccess::default())
            .unwrap();
        let table = sql!("CREATE TABLE mergus_store.kept AS SELECT range AS id FROM range(1000)");
        session.execute(&table, &[]).unwrap();
        drop(session);
        let today = self.directory.join(today);
        // A run made the folder of a store it did not find.
        if self.files.exists(&today).unwrap() {
            self.files.remove_dir_all(&today).unwrap();
        }
        self.files.rename_dir(&folder, &today).unwrap();
    }

    /// The code and the message of each store that is refused, with its hint.
    pub(super) fn refused(&self) -> Vec<(String, String)> {
        let found = check_stores(&self.ports(), &self.database, &self.view().unwrap());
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
/// refused, with the store of `prod` that the environment reads.
#[test]
fn mg_req_0530_each_store_without_its_data_is_refused() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    machine.env = "staging";
    // Nothing is published yet.
    assert_eq!(machine.refused(), []);
    let stores = ["staging", "prod"];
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
    for ((code, text), store) in refused.iter().zip(stores) {
        assert_eq!(code, "MG-0108", "{text}");
        let place = machine.directory.join(store).display().to_string();
        for said in ["Bring the whole folder", &place.replace('\\', "/")] {
            assert!(text.contains(said), "{said}: {text}");
        }
    }
}

/// MG-REQ-0530.6: a store whose `data` the project sets is refused when its catalog remembers
/// another place, which the hint names.
#[test]
fn mg_req_0530_a_store_set_elsewhere_is_refused() {
    let set = SHOP[0]
        .1
        .replace("/prod\"", "/prod\"\ndata = \"<directory>/other\"");
    let machine = Machine::new(&[("code/project.toml", &set)]);
    if !machine.has_ducklake() {
        return;
    }
    machine.moved_store("old-prod", "prod");
    let [(code, text)] = machine.refused().try_into().unwrap();
    assert_eq!(code, "MG-0506", "{text}");
    assert!(
        text.contains("old-prod") && text.contains("Put the data"),
        "{text}"
    );
}

/// MG-REQ-0543.3: a store that was made without encryption is refused once the project asks for it.
#[test]
fn mg_req_0543_3_a_store_of_the_other_encryption_is_refused() {
    let set = SHOP[0].1.replace("/prod\"", "/prod\"\nencrypted = true");
    let machine = Machine::new(&[("code/project.toml", &set)]);
    if !machine.has_ducklake() {
        return;
    }
    machine.moved_store("prod", "prod-made");
    let made = machine.directory.join("prod-made");
    let prod = machine.directory.join("prod");
    machine.files.rename_dir(&made, &prod).unwrap();
    let [(code, text)] = machine.refused().try_into().unwrap();
    assert_eq!(code, "MG-0512", "{text}");
    assert!(text.contains("encrypted = false"), "{text}");
}

/// MG-REQ-0530: a run of `prod` uses one store, and one of another environment that of `prod` too.
#[test]
fn mg_req_0530_a_run_has_the_store_of_prod_once() {
    let mut machine = Machine::new(&SHOP);
    let mut others = |env| {
        machine.env = env;
        let found = stores(&machine.ports(), &machine.view().unwrap()).unwrap();
        found.prod.map(|prod| prod.name)
    };
    assert_eq!(others("prod"), None);
    let prod = others("staging").unwrap();
    assert!(prod.contains("prod"), "{prod}");
}

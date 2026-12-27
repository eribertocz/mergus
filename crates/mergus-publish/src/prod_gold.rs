//! Where the gold of `prod` is, whatever environment is selected (MG-REQ-1206.2).

use mergus_contracts::{Text, Told, displayed, text};
use std::path::Path;

use mergus_adapter_ducklake::{Zone, ZoneStorage, resolve_location, zone_storage};
use mergus_catalog::CatalogStore;
use mergus_ports::FileSystem;
use mergus_project::{Configuration, PROD};

/// The code of a `prod` gold location that cannot be read (MG-REQ-1203.3).
pub const PROD_UNREADABLE: &str = "MG-1203";

/// The `prod` gold location, its pointer, its manifest or a pinned table cannot be read
/// (MG-REQ-1203.3): the code [`PROD_UNREADABLE`].
#[derive(Debug, thiserror::Error)]
pub struct ProdUnreadable {
    /// The `prod` gold location.
    pub location: String,
    /// Why.
    pub reason: Text,
}

impl Told for ProdUnreadable {
    fn text(&self) -> Text {
        text!(
            "publish-prod-unreadable",
            location = &self.location,
            reason = &self.reason
        )
    }
}

displayed!(ProdUnreadable);

/// The gold of `prod` of `configuration`: `[environments.prod].gold`, else `[gold]`
/// (MG-REQ-1206.2); `None` when it has none.
#[must_use]
pub fn prod_gold(configuration: &Configuration) -> Option<ZoneStorage> {
    let configuration = configuration.for_environment(PROD).ok()?;
    zone_storage(&configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold)
}

/// The catalog of the `prod` gold of the project at `root` with `configuration`, whatever
/// environment is selected; `None` when `prod` has no gold.
pub(crate) fn prod_catalog<'f>(
    files: &'f dyn FileSystem,
    root: &Path,
    configuration: &Configuration,
) -> Option<CatalogStore<'f>> {
    let gold = prod_gold(configuration)?;
    Some(CatalogStore::local(
        files,
        &resolve_location(root, &gold.location),
    ))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use mergus_ports::FileSystem;
    use mergus_project::read_configuration;
    use mergus_sim::SimFileSystem;

    use super::prod_catalog;

    #[test]
    fn mg_req_1206_2_the_catalog_of_prod_is_in_its_gold() {
        let (files, root) = (SimFileSystem::new(), Path::new("/p"));
        files.create_dir_all(root).unwrap();
        let none = "name = \"sales\"\n".to_owned();
        let local = format!("{none}[gold]\nprofile = \"local\"\nlocation = \"gold\"\n");
        let found = [none, local].map(|project| {
            let path = root.join("project.toml");
            files.write(&path, project.as_bytes()).unwrap();
            let configuration = read_configuration(&files, root).unwrap();
            prod_catalog(&files, root, &configuration).is_some()
        });
        assert_eq!(found, [false, true]);
    }
}

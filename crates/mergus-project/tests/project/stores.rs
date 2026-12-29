//! Where the parts of a project are (MG-REQ-0538) and what Mergus keeps on this computer
//! (MG-REQ-0540).

use std::path::{Path, PathBuf};

use mergus_ports::FileSystem as _;
use mergus_project::{
    Catalog, ConfigKind, Configuration, catalog_of, dev_folder, plain, read_configuration,
    secret_references, work_folder,
};
use mergus_sim::SimFileSystem;
use serde_json::{Value, json};

const ROOT: &str = "/work/shop";

/// The configuration of a project whose `project.toml` is `text`.
fn read(text: &str) -> Configuration {
    let files = SimFileSystem::new();
    let code = Path::new(ROOT).join("code");
    files.create_dir_all(&code).unwrap();
    files
        .write(&code.join("project.toml"), text.as_bytes())
        .unwrap();
    read_configuration(&files, Path::new(ROOT)).unwrap()
}

#[test]
fn mg_req_0538_a_project_has_its_parts_in_its_folder() {
    let root = Path::new(ROOT);
    let shop = read("name = \"shop\"\n");
    assert_eq!(shop.name(), "shop");
    assert_eq!(shop.files(root), root.join("files"));
    let store = shop.warehouse(root);
    assert_eq!(store.location, root.join("warehouse"));
    assert_eq!(store.data, root.join("warehouse/data"));
    assert_eq!(store.published, root.join("mergus/published"));
    let file = root.join("warehouse").join("catalog.sqlite");
    assert_eq!(store.catalog.name(), file.display().to_string());
    assert_eq!(store.catalog, Catalog::Sqlite { file });
    assert!(!store.encrypted && !store.in_object_store());
    // The kind of the catalog can be said, and it is the same store.
    let said = read("name = \"shop\"\n[warehouse]\ncatalog = \"sqlite\"\n");
    assert_eq!(said.warehouse(root), store);
}

#[test]
fn mg_req_0538_5_each_part_can_be_elsewhere() {
    let root = Path::new(ROOT);
    let shop = read(
        "name = \"shop\"\n[warehouse]\ncatalog = { secret = \"lake\" }\ndata = \"../data\"\n\
         encrypted = true\n[files]\nlocation = \"/company/./files\"\n",
    );
    let store = shop.warehouse(root);
    let secret = "{ secret = \"lake\" }".to_owned();
    assert_eq!(store.catalog.name(), secret);
    assert_eq!(store.catalog, Catalog::Postgres { secret });
    assert_eq!(store.data, Path::new("/work/data"));
    assert_eq!(store.published, Path::new("/work/data/published"));
    assert!(store.encrypted && !store.in_object_store());
    assert_eq!(shop.files(root), Path::new("/company/files"));
    let far = read("name = \"shop\"\n[warehouse]\ndata = \"s3://company/sales\"\n");
    let store = far.warehouse(root);
    assert!(store.in_object_store());
    assert_eq!(store.data, Path::new("s3://company/sales"));
    assert_eq!(plain(Path::new("/a/./b/../c")), Path::new("/a/c"));
}

/// MG-REQ-1205.1: the store that an environment has on this computer is no other one's.
#[test]
fn mg_req_1205_1_the_store_of_an_environment_is_its_own() {
    let shop = read("name = \"shop\"\n[environments.staging]\n[environments.dev-ana]\n");
    let root = Path::new(ROOT);
    let prod = shop.warehouse(root);
    let shop = shop.with_own_store(PathBuf::from("/cache/dev/ana"));
    assert_eq!(shop.warehouse(root).location, Path::new("/cache/dev/ana"));
    let staging = shop.for_environment("staging").unwrap();
    assert_eq!(staging.warehouse(root), prod);
}

#[test]
fn mg_req_0540_the_work_of_a_project_is_in_the_cache_of_the_user() {
    let (root, user) = (Path::new(ROOT), Path::new("/home/ana/.cache"));
    let shop = read("name = \"shop\"\n");
    assert_eq!(shop.cache(root, Some(user)), Some(user.join("mergus")));
    assert_eq!(shop.cache(root, None), None);
    let own = read("name = \"shop\"\n[cache]\nlocation = \"../fast\"\n");
    for user in [Some(user), None] {
        assert_eq!(own.cache(root, user), Some(root.join("../fast")));
    }
    // The first characters of the SHA-256 of the path of the project.
    let cache = Path::new("/c");
    let key = "dbea7844263c6ce6";
    assert_eq!(work_folder(cache, root), cache.join("work").join(key));
    let ana = dev_folder(cache, root, "dev-ana");
    assert_eq!(ana, cache.join("dev").join(key).join("dev-ana"));
    assert_ne!(
        work_folder(cache, root),
        work_folder(cache, Path::new("/work/tills"))
    );
}

/// MG-REQ-0536.1: the kind of operations is that of the catalog of `prod`, wherever it is said.
#[test]
fn mg_req_0536_1_the_catalog_of_prod_is_that_of_operations() {
    let of = |project: Value| catalog_of(&project).cloned();
    let own = json!({ "warehouse": { "catalog": "own" } });
    assert_eq!(of(own.clone()), Some(json!("own")));
    let mut prod = own;
    prod["environments"] = json!({
        "staging": { "warehouse": { "catalog": "staging" } },
        "prod": { "warehouse": { "catalog": "prod" } },
    });
    assert_eq!(of(prod), Some(json!("prod")));
    assert_eq!(of(json!({ "warehouse": {} })), None);
    assert_eq!(of(json!({})), None);
}

/// MG-REQ-0532.1: the word `sqlite` names no secret, and a catalog in PostgreSQL does.
#[test]
fn mg_req_0532_1_only_a_catalog_in_postgresql_has_a_secret() {
    let keys = |catalog: &str| {
        let text = format!(
            "name = \"shop\"\n[warehouse]\ncatalog = {catalog}\n\
             [environments.staging.warehouse]\ncatalog = {catalog}\n"
        );
        let found = secret_references(ConfigKind::Project, "code/project.toml", &text);
        found.into_iter().map(|used| used.key).collect::<Vec<_>>()
    };
    let both = [
        "warehouse.catalog",
        "environments.staging.warehouse.catalog",
    ];
    assert_eq!(keys("{ secret = \"lake\" }"), both);
    for other in ["\"sqlite\"", "\"{ secret = 'lake' }\""] {
        assert_eq!(keys(other), [""; 0], "{other}");
    }
}

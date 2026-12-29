//! MG-REQ-1206: the environments of `code/project.toml` and the configuration each one sees.

use std::path::{Path, PathBuf};

use mergus_ports::FileSystem;
use mergus_project::{
    Catalog, Configuration, LayoutError, ProjectError, is_dev, read_configuration,
};
use mergus_sim::SimFileSystem;

const ROOT: &str = "/project";

/// Reads the configuration of a simulated project whose `code/project.toml` is `toml`.
fn read(toml: &str) -> Result<Configuration, LayoutError> {
    let fs = SimFileSystem::new();
    fs.create_dir_all(&Path::new(ROOT).join("code"))?;
    fs.write(&Path::new(ROOT).join("code/project.toml"), toml.as_bytes())?;
    read_configuration(&fs, Path::new(ROOT))
}

/// MG-REQ-1206.1: an environment has the store that its `warehouse` gives, and that of `prod`
/// without one.
#[test]
fn mg_req_1206_environment_sees_its_own_store() {
    let toml = "name = \"sales\"\n[warehouse]\nlocation = \"/w\"\nencrypted = true\n\
                [environments.partner]\nwarehouse = { location = \"/p\" }\n\
                [environments.staging]\n";
    let configuration = read(toml).unwrap();
    assert_eq!(configuration.environments(), ["partner", "prod", "staging"]);
    let store = |name: &str| {
        let seen = configuration.for_environment(name).unwrap();
        seen.warehouse(Path::new(ROOT))
    };
    assert_eq!(store("prod").location, PathBuf::from("/w"));
    assert_eq!(store("staging"), store("prod"));
    assert_eq!(store("partner").location, PathBuf::from("/p"));
    assert!(!store("partner").encrypted);
    let undeclared = configuration.for_environment("stagin").unwrap_err();
    assert_eq!(undeclared.closest, "staging");

    let other_key = "name = \"sales\"\n[environments.prod]\nraw = 1\n";
    let Err(LayoutError::Invalid(problems)) = read(other_key) else {
        panic!("an environment holds only `warehouse` and `parameters`");
    };
    let keys: Vec<Option<&str>> = problems.iter().map(ProjectError::key).collect();
    assert_eq!(keys, [Some("environments.prod.raw")]);
}

#[test]
fn mg_req_1225_promotion_branch_in_project_toml() {
    let plain = read("name = \"sales\"\n").unwrap();
    assert_eq!(plain.promotion_branch(), "main");
    let named = read("name = \"sales\"\n[promotion]\nbranch = \"release\"\n").unwrap();
    assert_eq!(named.promotion_branch(), "release");

    let other_key = "name = \"sales\"\n[promotion]\nremote = \"origin\"\n";
    let Err(LayoutError::Invalid(problems)) = read(other_key) else {
        panic!("`[promotion]` holds only `branch`");
    };
    let keys: Vec<Option<&str>> = problems.iter().map(ProjectError::key).collect();
    assert_eq!(keys, [Some("promotion.remote")]);
}

/// MG-REQ-1205.1: the store of a `dev-*` environment is its own, on this computer, whatever
/// `code/project.toml` declares, and only its encryption is that of the project.
#[test]
fn mg_req_1205_1_dev_has_its_own_store() {
    for (name, dev) in [
        ("dev", true),
        ("dev-ana", true),
        ("devel", false),
        ("prod", false),
    ] {
        assert_eq!(is_dev(name), dev, "{name}");
    }
    let toml = "name = \"sales\"\n[warehouse]\ncatalog = { secret = \"pg\" }\n\
                data = \"/mnt/data\"\nencrypted = true\n";
    let configuration = read(toml).unwrap();
    let folder = PathBuf::from("/cache/dev/ab/dev-ana");
    let own = configuration.with_own_store(folder.clone());
    let store = own.warehouse(Path::new(ROOT));
    let file = folder.join("catalog.sqlite");
    assert_eq!(store.catalog, Catalog::Sqlite { file });
    assert_eq!(store.data, folder.join("data"));
    assert_eq!(store.published, folder.join("published"));
    assert!(store.encrypted);
}

/// MG-REQ-0538: a project that names no place has its four parts in its folder, and each place may
/// be another one; the published documents go with data that is elsewhere.
#[test]
fn mg_req_0538_the_places_of_a_project() {
    let root = Path::new(ROOT);
    let plain = read("name = \"sales\"\n").unwrap();
    let store = plain.warehouse(root);
    let file = root.join("warehouse/catalog.sqlite");
    assert_eq!(store.catalog, Catalog::Sqlite { file });
    assert_eq!(store.data, root.join("warehouse/data"));
    assert_eq!(store.published, root.join("mergus/published"));
    assert_eq!(plain.files(root), root.join("files"));
    assert!(!store.encrypted);

    // The default place, written, is the same place.
    let named = read("name = \"sales\"\n[warehouse]\ndata = \"./warehouse/data\"\n").unwrap();
    let published = named.warehouse(root).published;
    assert_eq!(published, root.join("mergus/published"));

    let elsewhere = "name = \"sales\"\n[warehouse]\nlocation = \"store\"\ndata = \"/mnt/data\"\n\
                     [files]\nlocation = \"../shared\"\n";
    let elsewhere = read(elsewhere).unwrap();
    let store = elsewhere.warehouse(root);
    let file = root.join("store/catalog.sqlite");
    assert_eq!(store.catalog, Catalog::Sqlite { file });
    assert_eq!(store.published, PathBuf::from("/mnt/data/published"));
    assert_eq!(elsewhere.files(root), PathBuf::from("/shared"));

    // MG-REQ-0538.5: with PostgreSQL the company says where its data is.
    let no_data = "name = \"sales\"\n[warehouse]\ncatalog = { secret = \"pg\" }\n";
    let Err(LayoutError::Invalid(problems)) = read(no_data) else {
        panic!("`data` is required with PostgreSQL");
    };
    assert!(problems[0].to_string().contains("data"), "{}", problems[0]);
}

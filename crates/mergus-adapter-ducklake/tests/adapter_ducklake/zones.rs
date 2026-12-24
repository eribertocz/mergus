//! Tests of the storage profiles of each zone (MG-REQ-0521).

use std::path::Path;

use mergus_adapter_ducklake::{
    Catalog, Clients, Profile, Zone, ZoneStorage, resolve_location, zone_storage,
};
use mergus_ports::{FileSystem, PortError};
use mergus_project::{LayoutError, read_configuration};
use mergus_sim::SimFileSystem;

const ROOT: &str = "/project";

/// One zone of each profile, with only the keys each one needs (MG-REQ-0521.1).
const THREE_ZONES: &str = "name = \"sales\"\n\
     [raw]\nprofile = \"local\"\nlocation = \"lake/raw\"\n\
     [gold]\nprofile = \"shared\"\nlocation = \"/srv/gold/\"\n\
     [ops]\nprofile = \"cloud\"\nlocation = \"s3://ops\"\ncatalog = { secret = \"ops_catalog\" }\n";

/// Writes `project` as the `project.toml` of a project at `ROOT`.
fn project(project: &str) -> Result<SimFileSystem, PortError> {
    let fs = SimFileSystem::new();
    let root = Path::new(ROOT);
    fs.create_dir_all(root)?;
    fs.write(&root.join("project.toml"), project.as_bytes())?;
    Ok(fs)
}

/// The codes of the `mergus-project` problems of `text`, or the zones it configures.
fn zones(text: &str) -> Result<Vec<ZoneStorage>, Vec<String>> {
    let fs = project(text).map_err(|error| vec![error.to_string()])?;
    match read_configuration(&fs, Path::new(ROOT)) {
        Ok(configuration) => Ok(zone_storage(&configuration)),
        Err(LayoutError::Invalid(problems)) => Err(problems
            .iter()
            .map(|problem| format!("{} {}", problem.code(), problem.key().unwrap_or_default()))
            .collect()),
        Err(other) => Err(vec![other.to_string()]),
    }
}

#[test]
fn mg_req_0521_profile_needs_no_more_keys() {
    // MG-REQ-0521.1: `local` and `shared` need only `location`; `cloud` adds `catalog`.
    let found = zones(THREE_ZONES).unwrap();
    let kinds: Vec<(Zone, Profile)> = found.iter().map(|zone| (zone.zone, zone.profile)).collect();
    assert_eq!(
        kinds,
        [
            (Zone::Raw, Profile::Local),
            (Zone::Gold, Profile::Shared),
            (Zone::Ops, Profile::Cloud)
        ]
    );
    let [raw, ..] = found.as_slice() else {
        panic!("three zones expected");
    };
    assert_eq!(
        raw.catalog,
        Catalog::DuckDb {
            file: "lake/raw/catalog.ducklake".to_owned()
        }
    );
    assert_eq!(
        raw.catalog.attach(None).as_deref(),
        Some("ducklake:lake/raw/catalog.ducklake")
    );
    assert_eq!(raw.data_path, "lake/raw/data/");
    assert_eq!(raw.clients, Clients::OneProcess);
    assert_eq!(raw.catalog.extension(), None);
}

#[test]
fn mg_req_0521_shared_and_cloud_defaults() {
    let found = zones(THREE_ZONES).unwrap();
    let [_, gold, ops] = found.as_slice() else {
        panic!("three zones expected");
    };
    assert_eq!(
        gold.catalog.attach(None).as_deref(),
        Some("ducklake:sqlite:/srv/gold/catalog.sqlite")
    );
    assert_eq!(gold.data_path, "/srv/gold/data/");
    assert_eq!(gold.clients, Clients::LocalProcesses);
    // MG-REQ-0521.3: `sqlite` only for a `shared` catalog, `postgres` only for `cloud`.
    assert_eq!(gold.catalog.extension(), Some("sqlite"));

    assert_eq!(
        ops.catalog,
        Catalog::Postgres {
            secret: "{ secret = \"ops_catalog\" }".to_owned()
        }
    );
    assert_eq!(ops.catalog.attach(None), None);
    assert_eq!(
        ops.catalog.attach(Some("dbname=ops host=pg")).as_deref(),
        Some("ducklake:postgres:dbname=ops host=pg")
    );
    assert_eq!(ops.data_path, "s3://ops");
    assert_eq!(ops.clients, Clients::Remote);
    assert_eq!(ops.catalog.extension(), Some("postgres"));
}

#[test]
fn mg_req_0521_overrides_and_other_keys() {
    // MG-REQ-0521.2: `catalog` and `data_path` override the defaults.
    let overridden = zones(
        "name = \"sales\"\n[gold]\nprofile = \"local\"\nlocation = \"gold\"\n\
         catalog = \"meta/gold.ducklake\"\ndata_path = \"/big/disk/\"\n",
    )
    .unwrap();
    assert_eq!(
        overridden[0].catalog.attach(None).as_deref(),
        Some("ducklake:meta/gold.ducklake")
    );
    assert_eq!(overridden[0].data_path, "/big/disk/");

    // Any other key is an error (MG-REQ-0361), and `cloud` cannot default its catalog.
    let other =
        zones("name = \"sales\"\n[gold]\nprofile = \"local\"\nlocation = \"g\"\nport = 1\n");
    assert_eq!(other.unwrap_err(), ["MG-0304 gold.port"]);
    let no_catalog =
        zones("name = \"sales\"\n[gold]\nprofile = \"cloud\"\nlocation = \"s3://g\"\n");
    assert_eq!(no_catalog.unwrap_err(), ["MG-0305 gold.catalog"]);
    let literal = zones(
        "name = \"sales\"\n[gold]\nprofile = \"cloud\"\nlocation = \"s3://g\"\ncatalog = \"pg\"\n",
    );
    assert_eq!(literal.unwrap_err(), ["MG-0305 gold.catalog"]);
    let no_location = zones("name = \"sales\"\n[gold]\nprofile = \"local\"\n");
    assert_eq!(no_location.unwrap_err(), ["MG-0305 gold.location"]);
    let server = zones("name = \"sales\"\n[gold]\nprofile = \"server\"\nlocation = \"g\"\n");
    assert_eq!(server.unwrap_err(), ["MG-0305 gold.profile"]);
}

#[test]
fn mg_req_0521_a_relative_location_is_under_the_project_root() {
    let root = Path::new(ROOT);
    assert_eq!(resolve_location(root, "lake/raw"), root.join("lake/raw"));
    assert_eq!(resolve_location(root, "/srv/gold"), Path::new("/srv/gold"));
}

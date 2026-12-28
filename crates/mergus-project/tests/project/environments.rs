//! MG-REQ-1206: the environments of `project.toml` and the configuration each one sees.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{Configuration, LayoutError, ProjectError, is_dev, read_configuration};
use mergus_sim::SimFileSystem;
use serde_json::json;

const ROOT: &str = "/project";

/// Reads the configuration of a simulated project whose `project.toml` is `toml`.
fn read(toml: &str) -> Result<Configuration, LayoutError> {
    let fs = SimFileSystem::new();
    fs.create_dir_all(Path::new(ROOT))?;
    fs.write(&Path::new(ROOT).join("project.toml"), toml.as_bytes())?;
    read_configuration(&fs, Path::new(ROOT))
}

#[test]
fn mg_req_1206_environment_sees_its_own_gold() {
    let toml = "name = \"sales\"\n[gold]\nprofile = \"local\"\nlocation = \"/g\"\n\
                [environments.dev]\ngold = { profile = \"shared\", location = \"/d\" }\n\
                [environments.qa]\n";
    let configuration = read(toml).unwrap();
    assert_eq!(configuration.environments(), ["dev", "prod", "qa"]);
    let gold =
        |name: &str| configuration.for_environment(name).unwrap().project.value["gold"].clone();
    assert_eq!(gold("prod"), json!({"profile": "local", "location": "/g"}));
    assert_eq!(gold("dev"), json!({"profile": "shared", "location": "/d"}));
    assert_eq!(gold("qa"), serde_json::Value::Null);
    let undeclared = configuration.for_environment("deb").unwrap_err();
    assert_eq!(undeclared.closest, "dev");

    let own = "name = \"sales\"\n[gold]\nprofile = \"local\"\nlocation = \"/g\"\n\
               [environments.prod.gold]\nprofile = \"local\"\nlocation = \"/p\"\n";
    let configuration = read(own).unwrap();
    let prod = configuration.for_environment("prod").unwrap();
    assert_eq!(prod.project.value["gold"]["location"], "/p");

    let other_key = "name = \"sales\"\n[environments.prod]\nraw = 1\n";
    let Err(LayoutError::Invalid(problems)) = read(other_key) else {
        panic!("an environment holds only `gold`");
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

/// MG-REQ-1205.1: raw and ops of a `dev-*` environment are local and its own, whatever
/// `project.toml` declares, and the rest stays.
#[test]
fn mg_req_1205_1_dev_has_its_own_raw_and_ops() {
    for (name, dev) in [
        ("dev", true),
        ("dev-ana", true),
        ("devel", false),
        ("prod", false),
    ] {
        assert_eq!(is_dev(name), dev, "{name}");
    }
    let toml = "name = \"sales\"\n[raw]\nprofile = \"cloud\"\nlocation = \"s3://b/raw\"\n\
                catalog = { secret = \"raw_catalog\" }\n[ops]\nprofile = \"local\"\nlocation = \"/o\"\n\
                failing_rows_sample = 0\n[gold]\nprofile = \"local\"\nlocation = \"/g\"\n";
    let configuration = read(toml).unwrap();
    let directory = Path::new("/cache/dev-ana");
    let own = configuration.clone().with_own_raw(Some(directory));
    let location = |zone: &str| directory.join(zone).display().to_string();
    let zone = |name: &str| own.project.value[name].clone();
    assert_eq!(
        zone("raw"),
        json!({"profile": "local", "location": location("raw")})
    );
    assert_eq!(
        zone("ops"),
        json!({"profile": "local", "location": location("ops"), "failing_rows_sample": 0})
    );
    assert_eq!(zone("gold"), configuration.project.value["gold"]);
    let none = configuration.with_own_raw(None);
    assert!(none.project.value.get("raw").is_none());
}

//! MG-REQ-1309 and MG-REQ-1351: the settings of phase 0.2.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_sim::{SimFileSystem, SimRandom};
use serde_json::Value;

use super::{Outcome, ROOT, Setup, nothing_kept, shop, work};

/// The flags, variables and user configuration file of one run.
type Inputs<'a> = (&'a [&'a str], &'a [(&'a str, &'a str)], Option<&'a str>);

/// The user configuration directory of the tests.
const CONFIG_DIR: &str = "/home/ana/.config";

/// Runs `mergus plan --json <args>` on `files` with `vars` and the user configuration file
/// `config`, when it is given.
fn plan(
    files: &SimFileSystem,
    args: &[&str],
    vars: &[(&str, &str)],
    config: Option<&str>,
) -> Outcome {
    if let Some(config) = config {
        let path = Path::new(CONFIG_DIR).join("mergus/config.toml");
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, config.as_bytes()).unwrap();
    }
    let mut full = vec!["plan", "--json"];
    full.extend_from_slice(args);
    let random = SimRandom::new(7);
    Setup {
        files,
        cwd: ROOT,
        args: &full,
        vars,
        random: &random,
        seed: 7,
        terminal: false,
        input: None,
    }
    .run_with_config_dir(Some(CONFIG_DIR))
}

/// The `max_parallel` of the only plan written in `files`.
fn written_max_parallel(files: &SimFileSystem) -> Value {
    let plans = files.list_dir(&work("plans")).unwrap();
    assert_eq!(plans.len(), 1, "{plans:?}");
    let plan: Value = serde_json::from_slice(&files.read(&plans[0]).unwrap()).unwrap();
    plan["max_parallel"].clone()
}

/// The `max_parallel` of the plan made with the flag, variable and file values given.
fn resolved(flag: Option<&str>, variable: Option<&str>, file: Option<&str>) -> Value {
    let files = shop();
    let args: Vec<&str> = flag
        .map(|value| vec!["--max-parallel", value])
        .unwrap_or_default();
    let vars: Vec<(&str, &str)> = variable
        .map(|value| vec![("MERGUS_MAX_PARALLEL", value)])
        .unwrap_or_default();
    let config = file.map(|value| format!("max_parallel = {value}\n"));
    let outcome = plan(&files, &args, &vars, config.as_deref());
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    written_max_parallel(&files)
}

#[test]
fn mg_req_1309_settings_precedence() {
    // Flags, then variables, then the user configuration file, then the default; the
    // `code/project.toml` levels have no `max_parallel` key in phase 0.2.
    assert_eq!(resolved(Some("1"), Some("2"), Some("3")), 1);
    assert_eq!(resolved(None, Some("2"), Some("3")), 2);
    assert_eq!(resolved(None, None, Some("3")), 3);
    assert_eq!(resolved(None, None, None), 4);
    assert_eq!(resolved(Some("5"), None, None), 5);
}

/// The `code/project.toml` of a project that names the places of its store, whose environment `staging`
/// has another one.
const PLACES: &str = "name = \"sales\"\n\n[warehouse]\nlocation = \"lake\"\nencrypted = true\n\n\
                      [environments.staging.warehouse]\nlocation = \"staging\"\n";

/// What `mergus doctor <args>` prints for the project of [`PLACES`], which declares no secret.
fn doctor(args: &[&str], vars: &[(&str, &str)], config: Option<&str>) -> Vec<String> {
    let files = super::project(&[("code/project.toml", PLACES)]);
    if let Some(config) = config {
        let path = Path::new(CONFIG_DIR).join("mergus/config.toml");
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, config.as_bytes()).unwrap();
    }
    let random = SimRandom::new(7);
    let outcome = Setup {
        files: &files,
        cwd: ROOT,
        args: &[&["doctor"], args].concat(),
        vars,
        random: &random,
        seed: 7,
        terminal: false,
        input: None,
    }
    .run_with_config_dir(Some(CONFIG_DIR));
    assert_eq!(
        (outcome.exit, outcome.stderr.as_str()),
        (0, ""),
        "{outcome:?}"
    );
    // What it says of the disks is tested with them.
    let lines = outcome.stdout.lines();
    lines
        .filter(|line| !line.starts_with("disk of "))
        .map(str::to_owned)
        .collect()
}

/// `doctor` shows each value the project works with and where it comes from, with no secret
/// declared too.
#[test]
fn mg_req_1309_doctor_shows_each_value_and_its_origin() {
    let project = "(`code/project.toml`)";
    let inside = |store: &str, part: &str| Path::new(store).join(part).display().to_string();
    let written = [
        format!("warehouse.location: lake {project}"),
        format!(
            "warehouse.catalog: {} (the default)",
            inside("lake", "catalog.sqlite")
        ),
        format!("warehouse.data: {} (the default)", inside("lake", "data")),
        format!("warehouse.encrypted: true {project}"),
        "files.location: files (the default)".to_owned(),
    ];
    let first = |environment: &str, parallel: &str| {
        let mut lines = vec![
            format!("environment: {environment}"),
            format!("max_parallel: {parallel}"),
        ];
        lines.extend(written.clone());
        lines
    };
    let default = "prod (the default)";
    assert_eq!(doctor(&[], &[], None), first(default, "4 (the default)"));
    let file = Some("max_parallel = 3\n");
    let path = Path::new(CONFIG_DIR).join("mergus").join("config.toml");
    let from_file = format!("3 (`{}`)", path.display());
    assert_eq!(doctor(&[], &[], file), first(default, &from_file));
    let variable = [("MERGUS_MAX_PARALLEL", "2")];
    let from_variable = "2 (the variable `MERGUS_MAX_PARALLEL`)";
    assert_eq!(doctor(&[], &variable, file), first(default, from_variable));

    let mut staging = first("staging (the flag `--env`)", "4 (the default)");
    let own = "(`[environments.staging]` of `code/project.toml`)";
    staging[2] = format!("warehouse.location: staging {own}");
    staging[3] = format!(
        "warehouse.catalog: {} (the default)",
        inside("staging", "catalog.sqlite")
    );
    staging[4] = format!(
        "warehouse.data: {} (the default)",
        inside("staging", "data")
    );
    staging[5] = "warehouse.encrypted: false (the default)".to_owned();
    assert_eq!(doctor(&["--env", "staging"], &[], None), staging);
}

#[test]
fn mg_req_1351_settings_sources_and_file() {
    // A missing file is empty: the default applies.
    assert_eq!(resolved(None, None, None), 4);
    // The file is `<config dir>/mergus/config.toml`, read through the `Environment` port.
    assert_eq!(resolved(None, None, Some("6")), 6);
    // An unknown key is an error with exit code 1, even when a flag sets the value.
    let files = shop();
    let unknown = plan(
        &files,
        &["--max-parallel", "2"],
        &[],
        Some("max_paralel = 2\n"),
    );
    assert_eq!(unknown.exit, 1);
    let diagnostic = &unknown.of("diagnostic")[0];
    assert_eq!(diagnostic["code"], "MG-1313");
    assert!(
        diagnostic["message"]
            .as_str()
            .unwrap()
            .contains("max_paralel")
    );
    let not_toml = plan(&shop(), &[], &[], Some("max_parallel = = 2\n"));
    assert_eq!(not_toml.of("diagnostic")[0]["code"], "MG-1313");
    // An integer from 1, wherever it comes from.
    let invalid: [Inputs<'_>; 4] = [
        (&["--max-parallel", "0"], &[], None),
        (&["--max-parallel", "two"], &[], None),
        (&[], &[("MERGUS_MAX_PARALLEL", "-1")], None),
        (&[], &[], Some("max_parallel = \"3\"\n")),
    ];
    for (args, vars, config) in invalid {
        let files = shop();
        let outcome = plan(&files, args, vars, config);
        assert_eq!(outcome.exit, 1, "{args:?} {vars:?} {config:?}");
        assert_eq!(outcome.of("diagnostic")[0]["code"], "MG-1312");
        nothing_kept(&files);
    }
}

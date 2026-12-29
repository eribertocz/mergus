//! MG-REQ-1104.1: `detail_days` and `summary_months` of `[operations]` in `code/project.toml`.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{LayoutError, read_configuration};
use mergus_sim::SimFileSystem;

const ROOT: &str = "/project";

fn read(project: &str) -> Result<mergus_project::Configuration, LayoutError> {
    let files = SimFileSystem::new();
    files.create_dir_all(&Path::new(ROOT).join("code"))?;
    files.write(
        &Path::new(ROOT).join("code/project.toml"),
        project.as_bytes(),
    )?;
    read_configuration(&files, Path::new(ROOT))
}

/// `code/project.toml` with `[operations]` and `keys`.
fn with(keys: &str) -> String {
    format!("name = \"sales\"\n[operations]\n{keys}")
}

#[test]
fn mg_req_1104_ops_retention_keys() {
    for keys in [
        "",
        "detail_days = 1\nsummary_months = 1\n",
        "detail_days = 3650\nsummary_months = 120\n",
    ] {
        let configuration = read(&with(keys)).unwrap();
        assert!(configuration.project.value["operations"].is_object());
    }
    for keys in [
        "detail_days = 0\n",
        "detail_days = 3651\n",
        "detail_days = \"30\"\n",
        "summary_months = 0\n",
        "summary_months = 121\n",
        "summary_months = 1.5\n",
    ] {
        match read(&with(keys)) {
            Err(LayoutError::Invalid(problems)) => {
                assert!(
                    problems
                        .iter()
                        .all(|problem| problem.path() == "code/project.toml"),
                    "{keys}"
                );
                assert!(!problems.is_empty(), "{keys}");
            }
            other => panic!("{keys}: expected a configuration error, got {other:?}"),
        }
    }
}

//! MG-REQ-0815.1: `failing_rows_sample` of `[operations]` in `code/project.toml`.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{LayoutError, read_configuration};
use mergus_sim::SimFileSystem;

const ROOT: &str = "/project";

fn read(keys: &str) -> Result<mergus_project::Configuration, LayoutError> {
    let project = format!("name = \"sales\"\n[operations]\n{keys}");
    let files = SimFileSystem::new();
    files.create_dir_all(&Path::new(ROOT).join("code"))?;
    files.write(
        &Path::new(ROOT).join("code/project.toml"),
        project.as_bytes(),
    )?;
    read_configuration(&files, Path::new(ROOT))
}

#[test]
fn mg_req_0815_failing_rows_sample_key() {
    assert_eq!(read("").unwrap().failing_rows_sample(), None);
    for value in [0, 1, 10_000] {
        let keys = format!("failing_rows_sample = {value}\n");
        assert_eq!(read(&keys).unwrap().failing_rows_sample(), Some(value));
    }
    for keys in [
        "failing_rows_sample = -1\n",
        "failing_rows_sample = 10001\n",
        "failing_rows_sample = 1.5\n",
        "failing_rows_sample = \"100\"\n",
    ] {
        assert!(matches!(read(keys), Err(LayoutError::Invalid(_))), "{keys}");
    }
}

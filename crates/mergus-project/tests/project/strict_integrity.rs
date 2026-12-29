//! MG-REQ-0805: `strict_integrity` in `code/project.toml`, a boolean that defaults to `false`.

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

#[test]
fn mg_req_0805_strict_integrity_key() {
    let default = read("name = \"sales\"\n").unwrap();
    assert!(!default.strict_integrity());
    let strict = read("name = \"sales\"\nstrict_integrity = true\n").unwrap();
    assert!(strict.strict_integrity());
    let lenient = read("name = \"sales\"\nstrict_integrity = false\n").unwrap();
    assert!(!lenient.strict_integrity());
    let Err(LayoutError::Invalid(problems)) =
        read("name = \"sales\"\nstrict_integrity = \"yes\"\n")
    else {
        panic!("a string is not a boolean");
    };
    assert_eq!(problems[0].key(), Some("strict_integrity"));
}

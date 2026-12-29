//! MG-REQ-0682: the `[python]` table of `code/project.toml`.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{Configuration, LayoutError, read_configuration};
use mergus_sim::SimFileSystem;

const ROOT: &str = "/project";

fn read(project: &str) -> Result<Configuration, LayoutError> {
    let files = SimFileSystem::new();
    files.create_dir_all(&Path::new(ROOT).join("code"))?;
    files.write(
        &Path::new(ROOT).join("code/project.toml"),
        project.as_bytes(),
    )?;
    read_configuration(&files, Path::new(ROOT))
}

#[test]
fn mg_req_0682_python_takes_one_interpreter() {
    let configuration =
        read("name = \"sales\"\n[python]\ninterpreter = \"tools/python\"\n").unwrap();
    assert_eq!(configuration.python_interpreter(), Some("tools/python"));
    for table in ["", "[python]\n"] {
        let text = format!("name = \"sales\"\n{table}");
        let configuration = read(&text).unwrap();
        assert_eq!(configuration.python_interpreter(), None);
    }
    for key in [
        "interpreter = \"\"",
        "interpreter = 3",
        "version = \"3.13\"",
    ] {
        let text = format!("name = \"sales\"\n[python]\n{key}\n");
        assert!(read(&text).is_err(), "{key}");
    }
}

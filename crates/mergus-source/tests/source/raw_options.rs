//! MG-REQ-0455.5: the options of a file table name raw columns by their raw names, as the
//! file gives them.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{LayoutError, read_configuration};
use mergus_sim::SimFileSystem;
use mergus_source::{SourceProblem, check_sources, file_options};

const ROOT: &str = "/project";

/// Reads a project whose one source `code/sources/exports.toml` holds `source`, then checks it. A
/// problem of `mergus-project` is returned as its code, any other failure as its message.
fn check(source: &str) -> Result<Vec<SourceProblem>, Vec<String>> {
    let fs = SimFileSystem::new();
    let root = Path::new(ROOT);
    let written = fs
        .create_dir_all(&root.join("code/sources"))
        .and_then(|()| fs.create_dir_all(&root.join("data")))
        .and_then(|()| fs.write(&root.join("code/project.toml"), b"name = \"sales\"\n"))
        .and_then(|()| fs.write(&root.join("code/sources/exports.toml"), source.as_bytes()));
    let failed = |message: String| vec![message];
    written.map_err(|error| failed(error.to_string()))?;
    match read_configuration(&fs, root) {
        Ok(configuration) => {
            let options = configuration
                .sources
                .iter()
                .find_map(|source| file_options(source, "orders"));
            assert_eq!(options.is_some(), source.starts_with("kind = \"files\""));
            check_sources(&fs, root, &configuration).map_err(|error| failed(error.to_string()))
        }
        Err(LayoutError::Invalid(problems)) => Err(problems
            .iter()
            .map(|problem| problem.code().to_owned())
            .collect()),
        Err(other) => Err(failed(other.to_string())),
    }
}

/// The codes of the problems of `source`.
fn codes(source: &str) -> Result<Vec<&'static str>, Vec<String>> {
    Ok(check(source)?.iter().map(SourceProblem::code).collect())
}

const DATABASE: &str =
    "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"erp\" }\n";

const TABLE: &str = "kind = \"files\"\nlocation = \"data\"\n\n[tables.orders]\n\
                     path = \"*.csv\"\nformat = \"csv\"\n";

#[test]
fn mg_req_0455_5_options_take_raw_names() {
    // `key`, `columns`, `deletes = { column = "<name>" }` and `rename` targets take raw names as
    // the file gives them, quoted when they need it.
    let raw = format!(
        "{TABLE}key = [\"Order ID\", \"nombre.c\"]\ndeletes = {{ column = \"Is Deleted\" }}\n\
         columns = {{ \"Placed At\" = \"TIMESTAMP\" }}\n\
         rename = {{ \"Fecha de alta\" = \"Fecha Alta\" }}\n"
    );
    assert_eq!(codes(&raw), Ok(Vec::new()));
    // A `[pii]` key splits at its first `.`: `orders.nombre.c` is column `nombre.c` of the
    // declared table `orders`, not a column of a table `orders.nombre`.
    let pii = format!(
        "{DATABASE}\n[tables.orders]\nkey = \"id\"\n\n[pii]\n\"orders.nombre.c\" = \"block\"\n\
         \"orders.Nombre Cliente\" = \"block\"\n"
    );
    assert_eq!(codes(&pii), Ok(Vec::new()));
}

//! The steps of a model as its files hold them: the operations that write a file (MG-REQ-0377),
//! the code of its fingerprint (MG-REQ-0678) and the schema of a step (MG-REQ-0674), on DuckDB's
//! parser. What an operation does to the text is tested in `mergus-project`.

#![cfg(test)]

mod edit;
mod fingerprint;
mod model;
mod python;

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_sim::SimFileSystem;

/// The root of every project of these tests.
pub const ROOT: &str = "/project";

/// The model under test.
pub const PATH: &str = "code/models/marts/fact_sales.sql";

/// A project with the models `fact_sales` holding `text`, `stg_orders` and `dim_store`, the
/// source `erp` with the tables `sales` and `stores`, and the seed `countries`.
pub fn project(text: &str) -> SimFileSystem {
    let files = SimFileSystem::new();
    for (path, text) in [
        (
            "code/project.toml",
            "name = \"sales\"\n[seeds.countries.columns]\nid = \"BIGINT\"\n",
        ),
        ("code/seeds/countries.csv", "id\n1\n"),
        (
            "code/sources/erp.toml",
            "kind = \"database\"\nengine = \"postgresql\"\n\
             connection = { secret = \"erp\" }\n[tables.sales]\n[tables.stores]\n",
        ),
        ("code/models/staging/stg_orders.sql", "SELECT 1 AS id\n"),
        ("code/models/marts/dim_store.sql", "SELECT 1 AS id\n"),
        (PATH, text),
    ] {
        let path = Path::new(ROOT).join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    }
    files
}

//! Tests of the form of a `.sql` file, which gives the same model (MG-REQ-0677).

use std::path::Path;

use mergus_plan::{Form, form_of, stored_name};
use mergus_ports::FileSystem;
use mergus_ports::real::RealSqlParser;
use mergus_project::read_layout;
use mergus_sim::{SimFileSystem, WrittenModel};

/// The form of `text`, the SQL of a model that reads `raw.orders`.
#[cfg(test)]
fn form(text: &str) -> Form {
    let files = SimFileSystem::new();
    let root = Path::new("/project");
    let orders = WrittenModel::external("raw.orders", &["id: int64"]);
    let model = WrittenModel::sql("gold.a", &["raw.orders"], &["id: int64"], text);
    for (path, text) in orders.files().into_iter().chain(model.files()) {
        let path = root.join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    }
    let layout = read_layout(&files, root).unwrap();
    form_of(&layout.models[0], &layout, text, &RealSqlParser::new()).unwrap()
}

#[test]
fn mg_req_0677_the_form_of_a_file_is_the_same_model() {
    let Form::Written(written) = form("WITH a AS (SELECT id FROM orders)   SELECT id FROM a")
    else {
        panic!("it has another form");
    };
    assert!(
        written.ends_with('\n') && written.contains("FROM orders"),
        "{written}"
    );
    assert_eq!(form(&written), Form::Same);
    // One that DuckDB does not read stays as it is.
    assert_eq!(form("SELECT id FRM   orders"), Form::Same);
    assert_eq!(form("SELECT id FROM   nothing"), Form::Same);
}

/// The table that keeps a model is named by its schema too, so that two of one name are two.
#[test]
fn mg_req_0389_a_stored_table_has_the_name_of_its_schema() {
    let hash = "0123456789abcdef";
    let [own, other, deep] = [
        "intermediate.orders",
        "stage.orders",
        "intermediate.sales.orders",
    ]
    .map(|name| stored_name(name, hash));
    assert!(own.starts_with("orders__0123"), "{own}");
    assert!(other.starts_with("stage.orders__0123"), "{other}");
    assert!(
        deep.starts_with("intermediate.sales.orders__0123"),
        "{deep}"
    );
}

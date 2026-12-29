//! The models `mergus diff` names (MG-REQ-1221).

use std::collections::BTreeMap;
use std::path::Path;

use super::{ROOT, on_a_project, project};
use crate::commands::diff::published_models;
use crate::commands::ports::Ports;

#[test]
fn mg_req_1221_a_published_table_is_of_its_model() {
    let files = project(&[
        ("code/project.toml", "name = \"sales\"\n"),
        ("code/models/gold/sales/orders.sql", "SELECT 1 AS id"),
        ("code/models/stg_orders.sql", "SELECT 1 AS id"),
    ]);
    on_a_project(|machine, call, _| {
        let files = &files;
        let models = published_models(
            &Ports::new(&crate::Ports { files, ..*machine }, call),
            Path::new(ROOT),
        );
        let expected = ("gold.sales.orders".to_owned(), "orders".to_owned());
        assert_eq!(models, BTreeMap::from([expected]));
    });
}

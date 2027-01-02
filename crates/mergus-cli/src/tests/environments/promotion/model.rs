//! MG-REQ-1224 and MG-REQ-1225: a new Ossie model reaches `prod` with the data it was validated
//! with, and only a commit of the promotion branch is promoted.

use std::path::Path;

use mergus_catalog::DocumentKind;
use mergus_ports::FileSystem;
use serde_json::Value;

use super::super::super::ROOT;
use super::super::super::publish::MODEL_HASH;
use super::super::{only_diagnostic, write};
use super::{FIRST, PROMOTE, SECOND, World};

/// The `model_hash` Menura gives the new Ossie model.
const NEW_MODEL_HASH: &str = "4e07408562bedb8b60ce05c1decfe3ad16b72230967de01f640b7e4729b49fce";

#[test]
fn mg_req_1224_model_and_data_promoted_together() {
    let Some(mut world) = World::new("model") else {
        return;
    };
    world.git.hashes.push(("sales_v2.yaml", NEW_MODEL_HASH));
    world.ran(7, &["run", "--json"]);
    assert_eq!(
        world.manifest("prod").model_hash.as_deref(),
        Some(MODEL_HASH)
    );

    // The change brings a new Ossie model: `staging` validates its catalog against it.
    write(&world.files, "code/ossie/sales_v2.yaml", "model: sales\n");
    write(&world.files, "code/ossie/latest", "sales_v2.yaml\n");
    world.changed("staging", 2, 8);
    let staging = world.manifest("staging");
    assert_eq!(staging.model_hash.as_deref(), Some(NEW_MODEL_HASH));
    let commands = world.git.menura_commands();
    let checked = |model: &str| {
        commands
            .iter()
            .any(|command| command.starts_with("integrity-checks") && command.contains(model))
    };
    assert!(checked("sales_v2.yaml"), "{commands:?}");

    // One pointer move takes the model and the data to `prod`; nothing is validated again.
    world.ran(9, &PROMOTE);
    assert_eq!(world.git.menura_commands(), commands);
    let promoted = world.manifest("prod");
    assert_eq!(promoted.model_hash.as_deref(), Some(NEW_MODEL_HASH));
    assert_eq!(promoted.schema_document_id, staging.schema_document_id);
    assert_eq!(promoted.state_document_id, staging.state_document_id);
    assert_eq!(promoted.tables, staging.tables);
}

/// Whether the column `id` of the table `table` may be null, in the `catalog_schema` that the
/// manifest of `environment` names.
#[cfg(test)]
fn nullable(world: &World, environment: &str, table: &str) -> Value {
    let id = world.manifest(environment).schema_document_id;
    let catalog = crate::tests::store_of(&world.files);
    let bytes = catalog.read_document(DocumentKind::Schema, &id).unwrap();
    let schema: Value = serde_json::from_slice(&bytes).unwrap();
    let mut relations = schema["relations"].as_array().unwrap().iter();
    let relation = relations.find(|it| it["source"] == table).unwrap();
    let mut columns = relation["columns"].as_array().unwrap().iter();
    let column = columns.find(|it| it["name"] == "id").unwrap();
    column["nullable"].clone()
}

#[test]
fn mg_req_0216_a_promoted_table_keeps_its_nullability() {
    let Some(world) = World::new("nullable") else {
        return;
    };
    let required = "pauta: 1\nname: gold.sales.orders\n\
                    inputs: {stg_orders: intermediate.stg_orders}\ncode: {duckdb: orders.sql}\n\
                    columns: {id: {type: int32, required: true}}\n";
    let declaration = "code/models/gold/sales/orders.model.yaml";
    write(&world.files, declaration, required);
    world.ran(7, &["run", "--json"]);
    // `staging` computes `big_orders` alone and copies the entry of `orders`.
    world.changed("staging", 2, 8);
    world.ran(9, &PROMOTE);
    for environment in ["staging", "prod"] {
        assert_eq!(nullable(&world, environment, "gold.sales.orders"), false);
        assert_eq!(nullable(&world, environment, "gold.sales.big_orders"), true);
    }
}

#[test]
fn mg_req_1225_promote_requires_main_commit() {
    let Some(world) = World::new("branch") else {
        return;
    };
    world.ran(7, &["run", "--json"]);
    let prod = world.manifest("prod");

    // `staging` is built from `SECOND`, which is not on `main` yet.
    world.git.set(|repository| repository.head = Some(SECOND));
    world.changed("staging", 2, 8);
    let refused = world.run(9, &PROMOTE);
    let message = only_diagnostic(&refused, "MG-1209");
    assert!(message.contains(SECOND), "{message}");
    assert!(message.contains("`main`"), "{message}");
    assert_eq!(refused.exit, 1, "{refused:?}");
    assert_eq!(world.manifest("prod"), prod);

    // No `git`, or outside a work tree: refused the same way.
    world.git.set(|repository| repository.head = None);
    only_diagnostic(&world.run(10, &PROMOTE), "MG-1209");

    // Once `SECOND` is merged into `main`, it is promoted.
    world.git.set(|repository| {
        repository.head = Some(SECOND);
        repository.main = vec![FIRST, SECOND];
    });
    world.ran(11, &PROMOTE);
    let promoted = world.manifest("prod");
    assert_eq!(promoted.source_commit.as_deref(), Some(SECOND));
    unclean(&world);
    named_branch(&world);
}

/// A manifest without `source_commit` is refused; when `prod` moved, the working tree is
/// checked before the run starts (MG-REQ-1225.2).
fn unclean(world: &World) {
    world.git.set(|repository| repository.dirty = true);
    world.changed("staging", 0, 12);
    let message = only_diagnostic(&world.run(13, &PROMOTE), "MG-1209");
    assert!(message.contains("`none`"), "{message}");

    world.git.set(|repository| repository.dirty = false);
    world.changed("prod", 1, 14);
    world.git.set(|repository| repository.dirty = true);
    let staging = world.manifest("staging");
    let replan = world.run(15, &PROMOTE);
    only_diagnostic(&replan, "MG-1209");
    assert!(replan.of("step_started").is_empty(), "{replan:?}");
    assert_eq!(world.manifest("staging"), staging);
}

/// `[promotion]` names the branch; a commit reachable from `origin` counts (MG-REQ-1225.1).
fn named_branch(world: &World) {
    let path = Path::new(ROOT).join("code/project.toml");
    let mut toml = String::from_utf8(world.files.read(&path).unwrap()).unwrap();
    toml.push_str("[promotion]\nbranch = \"release\"\n");
    world.files.write(&path, toml.as_bytes()).unwrap();
    world.git.set(|repository| repository.dirty = false);
    world.changed("staging", 2, 16);
    let message = only_diagnostic(&world.run(17, &PROMOTE), "MG-1209");
    assert!(message.contains("`release`"), "{message}");
    world
        .git
        .set(|repository| repository.origin_release = vec![SECOND]);
    world.ran(18, &PROMOTE);
}

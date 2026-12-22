//! MG-REQ-0128: the scenarios publish gold through the DuckLake adapter on the real database,
//! not through a model of gold. A publication of the scenarios' world declares the adapter's
//! capabilities, pins its tables at snapshots DuckLake committed, and leaves the catalog in a
//! DuckDB file on the real disk.

use std::path::Path;
use std::sync::Arc;

use mergus_adapter::{StorageAdapter, WriteMode};
use mergus_contracts::generated::mergus_manifest_v1::TableLevel;
use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use mergus_sim::SimCrash;

use crate::scenarios::files::RunFiles;
use crate::scenarios::lake::GoldFaults;
use crate::scenarios::world::{Checks, World, pinned};

/// Every file under `dir` on the real disk.
fn files_under(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for entry in RealFileSystem.list_dir(dir).unwrap_or_default() {
        if RealFileSystem.list_dir(&entry).is_ok() {
            found.extend(files_under(&entry));
        } else {
            found.push(entry.display().to_string());
        }
    }
    found
}

#[test]
fn mg_req_0128_simulation_uses_the_ducklake_adapter() {
    let world = World::new(&[TableLevel::A, TableLevel::C]);
    let crash = Arc::new(SimCrash::never());
    let files = RunFiles::new(&world.files, &crash, None);
    let mut gold = world
        .lake
        .open(&crash, None, GoldFaults::default(), 1)
        .unwrap();
    // The capabilities are those of the DuckLake adapter, which serves no concurrent client.
    let capabilities = gold.capabilities();
    assert!(!capabilities.concurrent_clients);
    assert!(capabilities.multi_table_transactions);
    let writes = vec![Some((WriteMode::Replace, vec![1, 2, 3])); 2];
    let published = world
        .publish(&files, &mut gold, 1, &writes, &mut Checks::default())
        .unwrap();
    drop(gold);
    // The pointer names the published manifest; each table at level A is pinned at a
    // snapshot DuckLake committed, and reads its rows there.
    let view = world.check_pointer().unwrap().unwrap();
    assert_eq!(view.id, published.manifest_id);
    let table = &view.manifest.tables[0];
    assert_eq!(table.level, TableLevel::A);
    let version = pinned(table).unwrap();
    assert_eq!(version.as_str(), world.lake.committed().to_string());
    assert_eq!(
        world.lake.rows_at(&table.physical, version.as_str()),
        Some(vec![1, 2, 3])
    );
    // DuckDB keeps the catalog in a file on the real disk, not in the simulated one.
    let metadata = Path::new(world.lake.metadata());
    let scratch = files_under(metadata.parent().unwrap());
    assert!(
        scratch.contains(&metadata.display().to_string()),
        "{scratch:?}"
    );
    assert!(!world.files.exists(metadata).unwrap());
}

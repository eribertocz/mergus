//! Other programs read the store while Mergus runs, when it is off and after it was removed.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, quote_integer, sql};

use super::{Reader, add, done, files, opening, refused, shop};
use crate::new_rows_run::{can_publish, in_shop};
use crate::support::{work_of, write};

/// The rows and their sum of the published table, found by the name of its declaration.
const TOTAL: &str = "SELECT count(*), sum(amount) FROM store.gold.\"sales.orders\"";

/// Changes the gold model of `root`, so that a run computes and publishes it again.
fn publish_again(root: &Path, more: u8) {
    write(
        &root.join("code/models/orders.sql"),
        sql!(
            "SELECT order_id, amount + {more} AS amount FROM stg_orders",
            more = quote_integer(usize::from(more))
        )
        .as_str(),
    );
    done(root, &["run"]);
}

/// MG-REQ-0018.2 and MG-REQ-0544.3: the same lines open the store while Mergus runs, when it is
/// off and when its work folder is not there, and each reader sees one whole version.
#[test]
fn mg_req_0018_store_opens_without_mergus() {
    if !can_publish() {
        return;
    }
    let root = shop("one-store-opens", "");
    done(&root, &["run"]);
    let opening = opening(&root);
    let whole = |more: i64| ("200".to_owned(), (201_000 + 200 * more).to_string());
    let read = || Reader::open(&opening)?.rows(TOTAL);
    assert_eq!(read().unwrap(), [whole(0)]);

    let versions: Vec<_> = (0..=2).map(whole).collect();
    let ended = AtomicBool::new(false);
    let seen = std::thread::scope(|scope| {
        let reading = scope.spawn(|| {
            let mut seen = Vec::new();
            while !ended.load(Ordering::SeqCst) {
                seen.extend(read().unwrap());
            }
            seen
        });
        for more in [1, 2] {
            publish_again(&root, more);
        }
        ended.store(true, Ordering::SeqCst);
        reading.join().unwrap()
    });
    assert!(seen.len() > 1, "read only {} times", seen.len());
    assert!(seen.iter().all(|row| versions.contains(row)), "{seen:?}");
    assert_eq!(read().unwrap(), [whole(2)]);

    RealFileSystem.remove_dir_all(&work_of(&root)).unwrap();
    assert_eq!(read().unwrap(), [whole(2)]);
}

/// MG-REQ-0544.5: with everything outside `warehouse/` removed, every table is read, encrypted
/// and not.
#[test]
fn mg_req_0544_stores_read_without_mergus() {
    if !can_publish() {
        return;
    }
    for encrypted in [false, true] {
        let toml = format!("[warehouse]\nencrypted = {encrypted}\n");
        let root = shop(&format!("one-store-alone-{encrypted}"), &toml);
        done(&root, &["run"]);
        let opening = opening(&root);
        assert_eq!(
            opening.iter().any(|line| line.contains("httpfs")),
            encrypted
        );

        RealFileSystem.remove_dir_all(&work_of(&root)).unwrap();
        for path in RealFileSystem.list_dir(&root).unwrap() {
            if path.ends_with("warehouse") {
                continue;
            }
            match RealFileSystem.list_dir(&path) {
                Ok(_) => RealFileSystem.remove_dir_all(&path).unwrap(),
                Err(_) => RealFileSystem.remove_file(&path).unwrap(),
            }
        }

        let mut reader = Reader::open(&opening).unwrap();
        assert_eq!(
            reader.rows(TOTAL).unwrap(),
            [("200".to_owned(), "201000".to_owned())]
        );
        let tables = reader.tables().unwrap();
        for (table, rows) in [
            ("raw.orders", 200),
            ("raw.orders__changes", 200),
            ("gold.sales.orders", 200),
            ("intermediate.stg_orders", 200),
        ] {
            assert_eq!(tables.get(table), Some(&rows), "{table}: {tables:?}");
        }
        let stored = |name: &&String| name.starts_with("intermediate.");
        // Its table and its name.
        assert_eq!(tables.keys().filter(stored).count(), 2, "{tables:?}");
    }
}

/// MG-REQ-0543: the files are encrypted when `project.toml` says so and not otherwise, and the
/// other answer later is refused before anything is written.
#[test]
fn mg_req_0543_company_decides_encryption() {
    if !can_publish() {
        return;
    }
    for encrypted in [false, true] {
        let toml = |encrypted: bool| format!("[warehouse]\nencrypted = {encrypted}\n");
        let root = shop(&format!("one-store-files-{encrypted}"), "");
        add(&root, &toml(encrypted));
        done(&root, &["run"]);
        let data = files(&root.join("warehouse/data"));
        assert!(!data.is_empty());
        // The first bytes of a Parquet file say whether its footer is encrypted.
        let first: &[u8] = if encrypted { b"PARE" } else { b"PAR1" };
        for (name, bytes) in &data {
            assert_eq!(&bytes[..4], first, "{name}");
        }

        let before = files(&root.join("warehouse"));
        in_shop(&root, &["INSERT INTO orders VALUES (900, 1, 'new')"]);
        let path = root.join("code/project.toml");
        let text = String::from_utf8(RealFileSystem.read(&path).unwrap()).unwrap();
        write(&path, &text.replace(&toml(encrypted), &toml(!encrypted)));
        let errors = refused(&root, &["run"]);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].0, "MG-0512", "{errors:?}");
        // Reading a catalog leaves files of SQLite beside it, which hold nothing.
        let mut after = files(&root.join("warehouse"));
        after.retain(|name, _| !name.ends_with("-wal") && !name.ends_with("-shm"));
        assert!(after == before, "the refused run changed the store");
    }
}

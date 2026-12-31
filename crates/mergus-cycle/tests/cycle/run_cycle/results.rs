//! The results kept in work: which a plan finds, and which a run deletes (MG-REQ-0707).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::path::Path;

use arrow::array::AsArray;
use arrow::datatypes::Int64Type;
use arrow::ipc::reader::FileReader;
use mergus_cycle::Run;
use mergus_plan::Plan;
use mergus_ports::{CancelToken, FileSystem};
use mergus_project::ReadProject;
use mergus_sim::SimFileSystem;

use crate::run_cycle::fixture::{
    COUNT, Log, at, cleared, database, end, fingerprint, models, orders, plan, plan_of, read,
    work as folder,
};

const CANDIDATES: &str = "work/candidates";

/// The fixture with the result of each of its three models in work, its project and the plan
/// of the run that left them.
#[cfg(test)]
fn finished() -> (SimFileSystem, ReadProject, Plan) {
    let files = orders(COUNT);
    let database = database();
    let project = read(&files);
    let run = Run::begin(&files, folder(), "run1", CancelToken::new()).unwrap();
    let first = plan(&project, run.available(), 4);
    let mut work = models(&files, &database, &project, &Log::default(), None);
    run.execute(&run.adopt(&first).unwrap(), &cleared(), &mut work)
        .unwrap();
    drop(work);
    end(run);
    (files, project, first)
}

/// MG-REQ-0707.1: a plan finds the results that are whole, and deletes none.
#[test]
fn mg_req_0707_a_plan_finds_whole_results_and_deletes_nothing() {
    let (files, _, first) = finished();
    let results = Run::results(&files, folder()).unwrap();
    assert_eq!(results.proved.len(), 3);
    // Asking for the results deletes nothing.
    files.create_dir_all(&at(CANDIDATES).join("half")).unwrap();
    assert_eq!(Run::results(&files, folder()).unwrap(), results);
    assert!(files.exists(&at(CANDIDATES).join("half")).unwrap());

    // One that lost its end does not open; one without a checksum is not whole.
    let result =
        |model: &str, file: &str| at(CANDIDATES).join(fingerprint(&first, model)).join(file);
    for (path, damaged) in [
        (result("intermediate.stg_orders", "result.arrow"), 20),
        (result("intermediate.stg_orders", "complete.json"), 3),
    ] {
        let whole = files.read(&path).unwrap();
        files.write(&path, &whole[..whole.len() - damaged]).unwrap();
        let found = Run::results(&files, folder()).unwrap();
        assert_eq!(found.proved.len(), 2, "{}", path.display());
        assert!(
            !found
                .proved
                .contains(&fingerprint(&first, "intermediate.stg_orders"))
        );
        files.remove_file(&path).unwrap();
        assert_eq!(Run::results(&files, folder()).unwrap(), found);
        files.write(&path, &whole).unwrap();
    }
}

/// MG-REQ-0707.2: a run of some models keeps the last result of the others of the project, and
/// deletes those of a model the project no longer has and those that name no model.
#[test]
fn mg_req_0707_a_run_of_some_models_keeps_the_results_of_the_others() {
    let (files, project, first) = finished();
    // A result whose record names no model.
    let unnamed = at(CANDIDATES).join(fingerprint(&first, "intermediate.orders_big"));
    let complete = unnamed.join("complete.json");
    let mut document: serde_json::Value =
        serde_json::from_slice(&files.read(&complete).unwrap()).unwrap();
    assert_eq!(document["model"], "intermediate.orders_big");
    document.as_object_mut().unwrap().remove("model");
    files
        .write(&complete, document.to_string().as_bytes())
        .unwrap();

    let kept = |model: &str| {
        let path = at(CANDIDATES).join(fingerprint(&first, model));
        files.exists(&path).unwrap()
    };
    let named = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    let only = |run: &Run<'_>| {
        plan_of(
            &project,
            run.available(),
            4,
            named(&["intermediate.stg_orders"]),
        )
    };
    let run = Run::begin(&files, folder(), "run2", CancelToken::new())
        .unwrap()
        .with_models(named(&[
            "intermediate.stg_orders",
            "intermediate.orders_count",
            "intermediate.orders_big",
        ]));
    run.adopt(&only(&run)).unwrap();
    end(run);
    assert!(
        kept("intermediate.stg_orders")
            && kept("intermediate.orders_count")
            && !kept("intermediate.orders_big")
    );

    let run = Run::begin(&files, folder(), "run3", CancelToken::new())
        .unwrap()
        .with_models(named(&["intermediate.orders_big"]));
    run.adopt(&only(&run)).unwrap();
    end(run);
    // What the plan names stays, whatever the models.
    assert!(kept("intermediate.stg_orders") && !kept("intermediate.orders_count"));
}

/// Changes one byte in the middle of the file `path`, whose end still opens; returns what it
/// held.
#[cfg(test)]
pub fn damage(files: &SimFileSystem, path: &Path) -> Vec<u8> {
    let whole = files.read(path).unwrap();
    let mut damaged = whole.clone();
    let middle = damaged.len() / 2;
    damaged[middle] ^= 0xff;
    files.write(path, &damaged).unwrap();
    whole
}

/// MG-REQ-0707.1 and MG-REQ-0803.3: a run deletes no result that failed its tests, which another
/// run may read or replace, whole or damaged; it takes none, and says which are damaged.
#[test]
fn mg_req_0707_a_failed_result_is_neither_taken_nor_deleted_by_a_check() {
    let (files, _, first) = finished();
    let dir = |model: &str| at(CANDIDATES).join(fingerprint(&first, model));
    for model in ["intermediate.orders_big", "intermediate.orders_count"] {
        files.write(&dir(model).join("failed"), b"").unwrap();
    }
    damage(&files, &dir("intermediate.orders_big").join("result.arrow"));
    // One that does not even open stays too.
    files
        .write(&dir("intermediate.orders_count").join("result.arrow"), b"")
        .unwrap();

    let run = Run::begin(&files, folder(), "run2", CancelToken::new()).unwrap();
    let whole = BTreeSet::from([fingerprint(&first, "intermediate.stg_orders")]);
    assert_eq!(run.available(), &whole);
    let every: BTreeSet<String> = [
        "intermediate.stg_orders",
        "intermediate.orders_big",
        "intermediate.orders_count",
    ]
    .map(|model| fingerprint(&first, model))
    .into();
    let damaged: BTreeSet<String> = every.difference(&whole).cloned().collect();
    assert_eq!(run.verify(&every).unwrap(), damaged);
    assert!(files.exists(&dir("intermediate.orders_big")).unwrap());
    assert!(files.exists(&dir("intermediate.orders_count")).unwrap());

    // Without the mark, the same check deletes it.
    let mark = dir("intermediate.orders_big").join("failed");
    files.remove_file(&mark).unwrap();
    assert_eq!(run.verify(&every).unwrap(), damaged);
    assert!(!files.exists(&dir("intermediate.orders_big")).unwrap());
    end(run);
}

/// MG-REQ-0707.1: a result computed again, while a damaged one that no step read is still there,
/// takes its place, and leaves no mark.
#[test]
fn mg_req_0707_a_result_computed_again_replaces_a_damaged_one() {
    let (files, project, first) = finished();
    let dir = at(CANDIDATES).join(fingerprint(&first, "intermediate.orders_big"));
    let rows = dir.join("result.arrow");
    let whole = damage(&files, &rows);

    let database = database();
    let run = Run::begin(&files, folder(), "run2", CancelToken::new()).unwrap();
    let again = plan(&project, &BTreeSet::new(), 1);
    let mut work = models(&files, &database, &project, &Log::default(), None);
    run.execute(&run.adopt(&again).unwrap(), &cleared(), &mut work)
        .unwrap();
    drop(work);
    end(run);
    assert_eq!(files.read(&rows).unwrap(), whole);
    assert!(!files.exists(&dir.join("failed")).unwrap());
    assert_eq!(Run::results(&files, folder()).unwrap().proved.len(), 3);
}

/// MG-REQ-0717.1: a model reads the pinned result of one its plan leaves out, though another
/// result of that one is in work.
#[test]
fn mg_req_0717_a_model_reads_the_pinned_result_of_one_left_out() {
    let (files, project, first) = finished();
    let result = |model: &str| {
        at(CANDIDATES)
            .join(fingerprint(&first, model))
            .join("result.arrow")
    };
    // Two of the three rows of `stg_orders`, published.
    let published = at("published.arrow");
    let two_rows = files.read(&result("intermediate.orders_big")).unwrap();
    files.write(&published, &two_rows).unwrap();
    // A complete result is never replaced.
    let counted = at(CANDIDATES).join(fingerprint(&first, "intermediate.orders_count"));
    files.remove_dir_all(&counted).unwrap();

    let database = database();
    let run = Run::begin(&files, folder(), "run2", CancelToken::new()).unwrap();
    let names = BTreeSet::from(["intermediate.orders_count".to_owned()]);
    let only = plan_of(&project, &BTreeSet::new(), 4, names);
    let pinned = BTreeMap::from([("intermediate.stg_orders".to_owned(), published)]);
    let adopted = run.adopt(&only).unwrap().with_pinned(pinned);
    let mut work = models(&files, &database, &project, &Log::default(), None);
    run.execute(&adopted, &cleared(), &mut work).unwrap();
    drop(work);
    end(run);

    let bytes = files.read(&result("intermediate.orders_count")).unwrap();
    let mut rows = FileReader::try_new(Cursor::new(bytes), None).unwrap();
    let counted = rows.next().unwrap().unwrap();
    assert_eq!(counted.column(0).as_primitive::<Int64Type>().values(), &[2]);
}

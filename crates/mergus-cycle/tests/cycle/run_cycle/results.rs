//! The results kept in work: which a plan finds, and which a run deletes (MG-REQ-0707).

use mergus_cycle::Run;
use mergus_plan::Plan;
use mergus_ports::CancelToken;
use mergus_ports::FileSystem;
use mergus_project::ReadProject;
use mergus_sim::SimFileSystem;

use crate::run_cycle::fixture::{
    COUNT, Log, at, cleared, database, end, fingerprint, models, orders, plan, plan_of, read, root,
};

const CANDIDATES: &str = ".mergus/work/candidates";

/// The fixture with the result of each of its three models in work, its project and the plan
/// of the run that left them.
#[cfg(test)]
fn finished() -> (SimFileSystem, ReadProject, Plan) {
    let files = orders(COUNT);
    let database = database();
    let project = read(&files);
    let run = Run::begin(&files, root(), "run1", CancelToken::new()).unwrap();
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
    let results = Run::results(&files, root()).unwrap();
    assert_eq!(results.len(), 3);
    // Asking for the results deletes nothing.
    files.create_dir_all(&at(CANDIDATES).join("half")).unwrap();
    assert_eq!(Run::results(&files, root()).unwrap(), results);
    assert!(files.exists(&at(CANDIDATES).join("half")).unwrap());

    // One that lost its end does not open; one without a checksum is not whole.
    let result =
        |model: &str, file: &str| at(CANDIDATES).join(fingerprint(&first, model)).join(file);
    for (path, damaged) in [
        (result("stg_orders", "result.arrow"), 20),
        (result("stg_orders", "complete.json"), 3),
    ] {
        let whole = files.read(&path).unwrap();
        files.write(&path, &whole[..whole.len() - damaged]).unwrap();
        let found = Run::results(&files, root()).unwrap();
        assert_eq!(found.len(), 2, "{}", path.display());
        assert!(!found.contains(&fingerprint(&first, "stg_orders")));
        files.remove_file(&path).unwrap();
        assert_eq!(Run::results(&files, root()).unwrap(), found);
        files.write(&path, &whole).unwrap();
    }
}

/// MG-REQ-0707.2: a run of some models keeps the last result of the others of the project, and
/// deletes those of a model the project no longer has and those that name no model.
#[test]
fn mg_req_0707_a_run_of_some_models_keeps_the_results_of_the_others() {
    let (files, project, first) = finished();
    // A result of an earlier version of Mergus names no model.
    let unnamed = at(CANDIDATES).join(fingerprint(&first, "orders_big"));
    let complete = unnamed.join("complete.json");
    let mut document: serde_json::Value =
        serde_json::from_slice(&files.read(&complete).unwrap()).unwrap();
    assert_eq!(document["model"], "orders_big");
    document.as_object_mut().unwrap().remove("model");
    files
        .write(&complete, document.to_string().as_bytes())
        .unwrap();

    let kept = |model: &str| {
        let path = at(CANDIDATES).join(fingerprint(&first, model));
        files.exists(&path).unwrap()
    };
    let named = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    let only = |run: &Run<'_>| plan_of(&project, run.available(), 4, named(&["stg_orders"]));
    let run = Run::begin(&files, root(), "run2", CancelToken::new())
        .unwrap()
        .with_models(named(&["stg_orders", "orders_count", "orders_big"]));
    run.adopt(&only(&run)).unwrap();
    end(run);
    assert!(kept("stg_orders") && kept("orders_count") && !kept("orders_big"));

    let run = Run::begin(&files, root(), "run3", CancelToken::new())
        .unwrap()
        .with_models(named(&["orders_big"]));
    run.adopt(&only(&run)).unwrap();
    end(run);
    // What the plan names stays, whatever the models.
    assert!(kept("stg_orders") && !kept("orders_count"));
}

//! Which models a result in work is of, when none of them computed it in the run that takes it
//! (MG-REQ-0707.2).

use mergus_ports::{FileSystem, Timestamp};

use crate::run_cycle::fixture::{at, fingerprint};
use crate::run_cycle::same_result::{BOTH, adopt, finished};

const CANDIDATES: &str = "work/candidates";

/// A model added with the SQL of another one takes its result, which then stays without it.
#[test]
fn mg_req_0707_2_a_new_model_keeps_the_result_it_takes() {
    for second in BOTH {
        let (files, read, planned) = finished(second);
        let shared = at(CANDIDATES).join(fingerprint(&planned, second));
        files.remove_dir_all(&shared.join("models")).unwrap();
        let bytes = files.read(&shared.join("complete.json")).unwrap();
        let document: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let first = document["model"].as_str().unwrap();
        let new = BOTH.into_iter().find(|name| *name != first).unwrap();
        adopt(
            &files,
            &read,
            "run2",
            &["intermediate.stg_orders", first, new],
            &["intermediate.stg_orders", new],
        );
        adopt(
            &files,
            &read,
            "run3",
            &["intermediate.stg_orders", new],
            &["intermediate.stg_orders"],
        );
        assert!(files.exists(&shared).unwrap(), "{new}");
        adopt(
            &files,
            &read,
            "run4",
            &["intermediate.stg_orders"],
            &["intermediate.stg_orders"],
        );
        assert!(!files.exists(&shared).unwrap(), "{new}");
    }
}

/// A model says that it went back to an earlier result, and says nothing of the one it has.
#[test]
fn mg_req_0707_2_only_an_earlier_result_is_taken_again() {
    let (files, read, planned) = finished("intermediate.orders_same");
    let there = [
        "intermediate.stg_orders",
        "intermediate.orders_big",
        "intermediate.orders_same",
    ];
    let candidates = at(CANDIDATES);
    let shared = candidates.join(fingerprint(&planned, "intermediate.orders_big"));
    let models = shared.join("models");
    files.remove_dir_all(&models).unwrap();
    let bytes = files.read(&shared.join("complete.json")).unwrap();
    let document: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let owner = document["model"].as_str().unwrap();
    adopt(
        &files,
        &read,
        "run2",
        &there,
        &["intermediate.stg_orders", owner],
    );
    assert!(!files.exists(&models.join(owner)).unwrap());

    // A newer result of the model, which its plan does not take.
    let newer = candidates.join("newer");
    files.create_dir_all(&newer).unwrap();
    let rows = files.read(&shared.join("result.arrow")).unwrap();
    files.write(&newer.join("result.arrow"), &rows).unwrap();
    files.write(&newer.join("complete.json"), &bytes).unwrap();
    files.set_modified(&newer.join("complete.json"), Timestamp::from_unix_nanos(1));
    adopt(
        &files,
        &read,
        "run3",
        &there,
        &["intermediate.stg_orders", owner],
    );
    assert!(files.exists(&models.join(owner)).unwrap());
}

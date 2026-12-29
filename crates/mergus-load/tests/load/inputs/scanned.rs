//! MG-REQ-0718.2: the raw tables whose files the bytes scanned sum are those the computed
//! steps read; a `skip` step reads nothing.

use std::sync::{Arc, Mutex};

use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_cycle::{Run, Work};
use mergus_ports::CancelToken;

use crate::inputs::world::{self, ERP, World};
use crate::inputs::{COUNTRIES, PROJECT};

#[test]
fn mg_req_0718_bytes_scanned_are_of_the_computed_steps_only() {
    let world = World::new(&[
        ("code/project.toml", PROJECT),
        ("code/sources/erp.toml", ERP),
        ("code/seeds/countries.csv", COUNTRIES),
        (
            "code/models/sales.sql",
            "SELECT sale_id FROM raw.erp__sales",
        ),
        (
            "code/models/codes.sql",
            "SELECT code FROM raw.seed__countries",
        ),
        ("code/models/fixed.sql", "SELECT 1 AS id"),
    ]);
    let project = world.read();
    let run = Run::begin(&world.files, world::root(), "run1", CancelToken::new()).unwrap();
    let plan = world::plan(&project, run.available());
    let adopted = run.adopt(&plan).unwrap();
    let inputs = world.inputs(&project, &plan);
    assert_eq!(
        inputs.scanned(&plan),
        ["raw.erp__sales", "raw.seed__countries"]
    );
    let mut work = Work {
        extractions: inputs.extractions(),
        raw_snapshot: None,
        models: world.probes(&project, &Arc::new(Mutex::new(Vec::new()))),
        bytes_scanned: None,
    };
    run.execute(&adopted, &world::cleared(), &mut work).unwrap();
    drop(work);
    world::end(run);

    // Every model has its result now: the next plan skips them all and scans nothing.
    let run = Run::begin(&world.files, world::root(), "run2", CancelToken::new()).unwrap();
    let plan = world::plan(&project, run.available());
    let steps = &plan.document().steps;
    assert!(steps.iter().all(|step| step.action == StepAction::Skip));
    let inputs = world.inputs(&project, &plan);
    assert!(inputs.scanned(&plan).is_empty());
    world::end(run);
}

//! The extractions of stage 5, run before the plan is made again (MG-REQ-0704.3).

use mergus_contracts::Text;
use mergus_cycle::{Executed, Run, RunError};
use mergus_load::Extraction;
use mergus_plan::StepFailure;
use mergus_ports::CancelToken;

use crate::run_cycle::fixture::{cleared, end, project, work};

/// An extraction that fails, or a run cancelled before it, ends stage 5 there.
#[test]
fn mg_req_0704_extraction_that_does_not_end_stops_the_run() {
    let files = project(&[("code/project.toml", "name = \"sales\"\n")]);
    let cancel = CancelToken::new();
    let run = Run::begin(&files, work(), "run1", cancel.clone()).unwrap();
    let ended = run.extract(&cleared(), vec![Box::new(|_cancel| Ok(()))]);
    assert_eq!(ended.unwrap(), None);
    let fails: Extraction<'_> = Box::new(|_cancel| {
        Err(StepFailure {
            rule: None,
            name: "raw.sales".to_owned(),
            code: None,
            message: Text::verbatim("no network"),
        })
    });
    let error = run.extract(&cleared(), vec![fails]).unwrap_err();
    assert!(matches!(error, RunError::Extraction(_)), "{error:?}");
    cancel.cancel();
    let never: Extraction<'_> = Box::new(|_cancel| panic!("extracted after the cancellation"));
    let ended = run.extract(&cleared(), vec![never]).unwrap();
    assert!(matches!(ended, Some(Executed::Cancelled)), "{ended:?}");
    end(run);
}

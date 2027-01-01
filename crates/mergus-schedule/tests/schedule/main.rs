//! The integration tests of `mergus-schedule`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9).

mod decisions;
mod driver;
mod loads;
mod safety;
#[path = "../../../mergus-load/tests/load/simulation.rs"]
mod simulation;
mod simultaneous;
mod state;
mod tick;
mod world;

#[test]
fn mg_req_1318_a_schedule_error_is_shown_in_english() {
    let running = mergus_schedule::ScheduleError::Running {
        environment: "prod".to_owned(),
        host: Some("till".to_owned()),
        pid: Some("41".to_owned()),
    };
    assert_eq!(
        running.to_string(),
        "a scheduler of `prod` already runs on `till` with process id 41"
    );
}

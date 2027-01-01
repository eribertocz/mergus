//! The commands that run models, publish them and follow them.

use super::commands;

commands! {
    /// Gives how a run goes, or waits for its end (MG-REQ-1316).
    ///
    /// # Errors
    ///
    /// Fails with [`Stopped`] when its exit code is not 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/runtime/command/example.rs"));
    /// # fn main() { on_a_project(|ports, call, listener| {
    /// let arguments = [Argument::Positional("01ARZ3NDEKTSV4RRFFQ69G5FAV")];
    /// let request = RunStatusRequest::new(arguments).unwrap();
    /// let stopped = run_status(ports, call, &request, listener).unwrap_err();
    /// // There is no such run.
    /// assert_eq!(stopped.0.exit_code, 1);
    /// # }) }
    /// ```
    pub fn run_status(RunStatusRequest) is RunStatus;

    /// Moves an environment back to its previous manifest (MG-REQ-1226).
    ///
    /// # Errors
    ///
    /// Fails with [`Stopped`] when its exit code is not 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/runtime/command/example.rs"));
    /// # fn main() { on_a_project(|ports, call, listener| {
    /// let arguments = [Argument::Positional("prod"), Argument::Flag("--dry-run")];
    /// let request = RollbackRequest::new(arguments).unwrap();
    /// let stopped = rollback(ports, call, &request, listener).unwrap_err();
    /// // Nothing was published before.
    /// assert!(stopped.error().is_some());
    /// # }) }
    /// ```
    pub fn rollback(RollbackRequest) is Rollback;

    /// Runs the models when they are due, until it is cancelled (MG-REQ-0748).
    ///
    /// # Errors
    ///
    /// Fails with [`Stopped`] when its exit code is not 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/runtime/command/example.rs"));
    /// # fn main() { on_a_project(|ports, call, listener| {
    /// call.cancel.cancel();
    /// let done = schedule(ports, call, &ScheduleRequest::new([]).unwrap(), listener).unwrap();
    /// assert_eq!(done.exit_code, 0);
    /// # }) }
    /// ```
    pub fn schedule(ScheduleRequest) is Schedule;

    /// Pauses the schedule of an environment (MG-REQ-0750).
    ///
    /// # Errors
    ///
    /// Fails with [`Stopped`] when its exit code is not 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/runtime/command/example.rs"));
    /// # fn main() { on_a_project(|ports, call, listener| {
    /// let request = SchedulePauseRequest::new([]).unwrap();
    /// let done = schedule_pause(ports, call, &request, listener).unwrap();
    /// assert!(matches!(done.outcome, Some(Outcome::ScheduleChanged { paused: true, .. })));
    /// # }) }
    /// ```
    pub fn schedule_pause(SchedulePauseRequest) is SchedulePause;

    /// Resumes the schedule of an environment (MG-REQ-0750).
    ///
    /// # Errors
    ///
    /// Fails with [`Stopped`] when its exit code is not 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/runtime/command/example.rs"));
    /// # fn main() { on_a_project(|ports, call, listener| {
    /// let request = ScheduleResumeRequest::new([]).unwrap();
    /// let done = schedule_resume(ports, call, &request, listener).unwrap();
    /// assert!(matches!(done.outcome, Some(Outcome::ScheduleChanged { paused: false, .. })));
    /// # }) }
    /// ```
    pub fn schedule_resume(ScheduleResumeRequest) is ScheduleResume;

    /// Gives when each model is due next (MG-REQ-0750).
    ///
    /// # Errors
    ///
    /// Fails with [`Stopped`] when its exit code is not 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/runtime/command/example.rs"));
    /// # fn main() { on_a_project(|ports, call, listener| {
    /// let request = ScheduleStatusRequest::new([]).unwrap();
    /// let done = schedule_status(ports, call, &request, listener).unwrap();
    /// let Some(Outcome::Document(document)) = done.outcome else { panic!() };
    /// assert_eq!(document.value()["contract"], "mergus_schedule");
    /// # }) }
    /// ```
    pub fn schedule_status(ScheduleStatusRequest) is ScheduleStatus;

    /// Backfills an incremental model from a date (MG-REQ-0657).
    ///
    /// # Errors
    ///
    /// Fails with [`Stopped`] when its exit code is not 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/runtime/command/example.rs"));
    /// # fn main() { on_a_project(|ports, call, listener| {
    /// let arguments = [Argument::Positional("orders"), Argument::Option("--from", "2026-01-01")];
    /// let request = BackfillRequest::new(arguments).unwrap();
    /// let stopped = backfill(ports, call, &request, listener).unwrap_err();
    /// // `orders` is computed whole.
    /// assert!(stopped.error().is_some());
    /// # }) }
    /// ```
    pub fn backfill(BackfillRequest) is Backfill;

    /// Computes the selected models and publishes them (MG-REQ-0710).
    ///
    /// A [`Listener`] that fails while the run goes on does not stop the models under way: what
    /// they computed stays as candidates, nothing is published, and the run still journals its
    /// end and frees its lock.
    ///
    /// # Errors
    ///
    /// Fails with [`Stopped`] when its exit code is not 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/runtime/command/example.rs"));
    /// # fn main() { on_a_project(|ports, call, listener| {
    /// let done = run(ports, call, &RunRequest::new([]).unwrap(), listener).unwrap();
    /// // This project has no gold: its results stay as candidates.
    /// assert!(matches!(done.outcome, Some(Outcome::Ran { computed: 1, manifest_id: None, .. })));
    /// # }) }
    /// ```
    pub fn run(RunRequest) is Run;

    /// Loads the tables of raw, all of them or those named, and computes no model
    /// (MG-REQ-0756.2).
    ///
    /// # Errors
    ///
    /// Fails with [`Stopped`] when its exit code is not 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/runtime/command/example.rs"));
    /// # fn main() { on_a_project(|ports, call, listener| {
    /// let done = load(ports, call, &LoadRequest::new([]).unwrap(), listener).unwrap();
    /// // This project has no source.
    /// let Some(Outcome::Loaded(loaded)) = done.outcome else { panic!() };
    /// assert!(loaded.tables.is_empty());
    /// # }) }
    /// ```
    pub fn load(LoadRequest) is Load;

    /// Moves `prod` to the manifest of another environment (MG-REQ-1222).
    ///
    /// # Errors
    ///
    /// Fails with [`Stopped`] when its exit code is not 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/runtime/command/example.rs"));
    /// # fn main() { on_a_project(|ports, call, listener| {
    /// let arguments = [Argument::Positional("dev-ana"), Argument::Option("--to", "prod")];
    /// let request = PromoteRequest::new(arguments).unwrap();
    /// let stopped = promote(ports, call, &request, listener).unwrap_err();
    /// // The project does not declare it.
    /// assert_eq!(stopped.error().unwrap().code, "MG-1201");
    /// # }) }
    /// ```
    pub fn promote(PromoteRequest) is Promote;

    /// Checks the project after each save and shows the models saved, until it is cancelled
    /// (MG-REQ-1308).
    ///
    /// # Errors
    ///
    /// Fails with [`Stopped`] when its exit code is not 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/runtime/command/example.rs"));
    /// # fn main() { on_a_project(|ports, call, listener| {
    /// call.cancel.cancel();
    /// let done = dev(ports, call, &DevRequest::new([]).unwrap(), listener).unwrap();
    /// assert_eq!(done.exit_code, 0);
    /// # }) }
    /// ```
    pub fn dev(DevRequest) is Dev;

    /// Serves the interface of the project to the browser of the person who starts it, until it
    /// is cancelled (MG-REQ-1430).
    ///
    /// # Errors
    ///
    /// Fails with [`Stopped`] when its exit code is not 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/runtime/command/example.rs"));
    /// # fn main() { on_a_project(|ports, call, listener| {
    /// let request = UiRequest::new([Argument::Flag("--no-open")]).unwrap();
    /// let stopped = ui(ports, call, &request, listener).unwrap_err();
    /// // This call has no interface to serve.
    /// assert_eq!(stopped.error().unwrap().code, "MG-1304");
    /// # }) }
    /// ```
    pub fn ui(UiRequest) is Ui;
}

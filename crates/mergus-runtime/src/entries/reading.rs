//! The commands that read the project and compute what they show, publishing nothing.

use super::commands;

commands! {
    /// Lists the selected models and why each one is (MG-REQ-1305), or every parameter a step
    /// may use (MG-REQ-0698).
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
    /// let request = LsRequest::new([Argument::Positional("orders")]).unwrap();
    /// let done = ls(ports, call, &request, listener).unwrap();
    /// let Some(Outcome::Result(result)) = done.outcome else { panic!() };
    /// assert_eq!(result.models.unwrap()[0].name, "orders");
    /// # }) }
    /// ```
    pub fn ls(LsRequest) is Ls;

    /// Explains a code of the error catalog, or a model with its options
    /// (MG-REQ-1310, MG-REQ-1352).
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
    /// let request = ExplainRequest::new([Argument::Positional("MG-1310")]).unwrap();
    /// let done = explain(ports, call, &request, listener).unwrap();
    /// let Some(Outcome::Result(result)) = done.outcome else { panic!() };
    /// assert_eq!(result.catalog.unwrap().code, "MG-1310");
    /// # }) }
    /// ```
    pub fn explain(ExplainRequest) is Explain;

    /// Writes the plan of the selected models, which executes nothing (MG-REQ-0746).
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
    /// let request = PlanRequest::new([]).unwrap();
    /// let done = plan(ports, call, &request, listener).unwrap();
    /// let Some(Outcome::Planned { steps, .. }) = done.outcome else { panic!() };
    /// assert_eq!((steps[0].model.as_str(), steps[0].action.as_str()), ("orders", "compute"));
    /// # }) }
    /// ```
    pub fn plan(PlanRequest) is Plan;

    /// Computes a step of a model on all the rows of its inputs and gives some of its rows
    /// (MG-REQ-0680).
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
    /// let arguments = [Argument::Positional("orders"), Argument::Option("--limit", "5")];
    /// let request = PreviewRequest::new(arguments).unwrap();
    /// let done = preview(ports, call, &request, listener).unwrap();
    /// let Some(Outcome::Result(result)) = done.outcome else { panic!() };
    /// let shown = result.preview.unwrap();
    /// assert_eq!((shown.row_count, shown.untrusted_rows[0][0].text.as_deref()), (1, Some("1")));
    /// # }) }
    /// ```
    pub fn preview(PreviewRequest) is Preview;
}

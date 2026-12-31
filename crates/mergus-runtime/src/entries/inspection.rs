//! The commands that read what was published, and look after the state.

use super::commands;

commands! {
    /// Gives the health of each published table (MG-REQ-1121).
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
    /// let request = StatusRequest::new([]).unwrap();
    /// let stopped = status(ports, call, &request, listener).unwrap_err();
    /// // Nothing is published yet.
    /// assert_eq!(stopped.error().unwrap().code, "MG-1206");
    /// # }) }
    /// ```
    pub fn status(StatusRequest) is Status;

    /// Gives what a table or a column comes from, or feeds (MG-REQ-1122).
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
    /// let arguments = [Argument::Positional("orders"), Argument::Flag("--upstream")];
    /// let request = LineageRequest::new(arguments).unwrap();
    /// let stopped = lineage(ports, call, &request, listener).unwrap_err();
    /// // Nothing is published yet.
    /// assert_eq!(stopped.0.exit_code, 1);
    /// # }) }
    /// ```
    pub fn lineage(LineageRequest) is Lineage;

    /// Gives how a table was at a time (MG-REQ-1123).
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
    /// let arguments = [
    ///     Argument::Positional("orders"),
    ///     Argument::Option("--at", "2026-11-22T10:00:00Z"),
    /// ];
    /// let request = AuditRequest::new(arguments).unwrap();
    /// let stopped = audit(ports, call, &request, listener).unwrap_err();
    /// // Nothing was published then.
    /// assert_eq!(stopped.0.exit_code, 1);
    /// # }) }
    /// ```
    pub fn audit(AuditRequest) is Audit;

    /// Walks the hash chains of the audit log and of the manifests (MG-REQ-1054).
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
    /// let request = AuditVerifyRequest::new([]).unwrap();
    /// let done = audit_verify(ports, call, &request, listener).unwrap();
    /// assert!(matches!(done.outcome, Some(Outcome::ChainsWhole { entries: 0, .. })));
    /// # }) }
    /// ```
    pub fn audit_verify(AuditVerifyRequest) is AuditVerify;

    /// Compares two environments (MG-REQ-1221).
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
    /// let arguments = [Argument::Positional("prod"), Argument::Positional("dev")];
    /// let request = DiffRequest::new(arguments).unwrap();
    /// let stopped = diff(ports, call, &request, listener).unwrap_err();
    /// // The project declares no environment `dev`.
    /// assert_eq!(stopped.error().unwrap().code, "MG-1201");
    /// # }) }
    /// ```
    pub fn diff(DiffRequest) is Diff;

    /// Checks a copy of the durable places of a project (MG-REQ-1551).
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
    /// let request = BackupVerifyRequest::new([Argument::Positional("copy")]).unwrap();
    /// let stopped = backup_verify(ports, call, &request, listener).unwrap_err();
    /// // There is no copy there.
    /// assert_eq!(stopped.error().unwrap().code, "MG-1502");
    /// # }) }
    /// ```
    pub fn backup_verify(BackupVerifyRequest) is BackupVerify;

    /// Says why the scheduler ran a model, or did not (MG-REQ-0740).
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
    /// let request = WhyRequest::new([Argument::Positional("intermediate.orders")]).unwrap();
    /// let done = why(ports, call, &request, listener).unwrap();
    /// let Some(Outcome::Document(document)) = done.outcome else { panic!() };
    /// assert_eq!(document.value()["model"], "intermediate.orders");
    /// # }) }
    /// ```
    pub fn why(WhyRequest) is Why;

    /// Gives how other programs open the store, with no secret (MG-REQ-0544.4).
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
    /// let request = CatalogOpenRequest::new([]).unwrap();
    /// let done = catalog_open(ports, call, &request, listener).unwrap();
    /// let Some(Outcome::StoreOpens(opens)) = done.outcome else { panic!() };
    /// assert_eq!(opens.duckdb.last().unwrap(), "USE store.gold;");
    /// # }) }
    /// ```
    pub fn catalog_open(CatalogOpenRequest) is CatalogOpen;

    /// Gives a table another name, in the files of the project and in its store
    /// (MG-REQ-0387.4, MG-REQ-0390).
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
    /// let names = ["intermediate.orders", "gold.orders"].map(Argument::Positional);
    /// let done = mv(ports, call, &MvRequest::new(names).unwrap(), listener).unwrap();
    /// let Some(Outcome::TableRenamed { renamed, .. }) = done.outcome else { panic!() };
    /// assert_eq!(renamed.unwrap().1, "gold.orders");
    /// # }) }
    /// ```
    pub fn mv(MvRequest) is Mv;

    /// Takes the catalog and the operations of a project from SQLite to PostgreSQL, or back
    /// (MG-REQ-0535).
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
    /// let request = CatalogMoveRequest::new([Argument::Option("--to", "sqlite")]).unwrap();
    /// let done = catalog_move(ports, call, &request, listener).unwrap();
    /// // The project has it there already.
    /// assert!(matches!(done.outcome, Some(Outcome::CatalogStays)));
    /// # }) }
    /// ```
    pub fn catalog_move(CatalogMoveRequest) is CatalogMove;
}

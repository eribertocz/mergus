//! The commands that write and check a project.

use super::commands;

commands! {
    /// Creates a project in the current directory (MG-REQ-1301).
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
    /// let arguments = [Argument::Option("--name", "shop"), Argument::Flag("--dry-run")];
    /// let request = InitRequest::new(arguments).unwrap();
    /// let stopped = init(ports, call, &request, listener).unwrap_err();
    /// // This directory holds a project already.
    /// assert_eq!(stopped.error().unwrap().code, "MG-1307");
    /// # }) }
    /// ```
    pub fn init(InitRequest) is Init;

    /// Creates the file of a model (MG-REQ-1303).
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
    /// let arguments = [Argument::Positional("customers"), Argument::Flag("--dry-run")];
    /// let request = NewModelRequest::new(arguments).unwrap();
    /// let done = new_model(ports, call, &request, listener).unwrap();
    /// assert!(matches!(done.outcome, Some(Outcome::Created { dry_run: true, .. })));
    /// # }) }
    /// ```
    pub fn new_model(NewModelRequest) is NewModel;

    /// Drafts the declaration of a model or of a loaded table (MG-REQ-0609).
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
    /// let request = DeclareRequest::new([Argument::Positional("gold.nothing")]).unwrap();
    /// let stopped = declare(ports, call, &request, listener).unwrap_err();
    /// // No table of the project has that name.
    /// assert_eq!(stopped.0.exit_code, 2);
    /// # }) }
    /// ```
    pub fn declare(DeclareRequest) is Declare;

    /// Creates the file of a source (MG-REQ-1304).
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
    /// let request = AddSourceRequest::new([Argument::Positional("crm")]).unwrap();
    /// let done = add_source(ports, call, &request, listener).unwrap();
    /// assert!(ports.files.exists("/work/shop/code/sources/crm.toml".as_ref()).unwrap());
    /// assert!(matches!(done.outcome, Some(Outcome::Created { dry_run: false, .. })));
    /// # }) }
    /// ```
    pub fn add_source(AddSourceRequest) is AddSource;

    /// Stores the value of a secret in the keychain (MG-REQ-1007).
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
    /// let request = SecretSetRequest::new([Argument::Positional("shop_password")]).unwrap();
    /// // Nobody gives the value: an empty one is refused.
    /// let stopped = secret_set(ports, call, &request, listener).unwrap_err();
    /// assert_eq!(stopped.error().unwrap().code, "MG-1001");
    /// # }) }
    /// ```
    pub fn secret_set(SecretSetRequest) is SecretSet;

    /// Says the origin of each setting (MG-REQ-1309) and where each secret reference of the
    /// sources resolves (MG-REQ-1004).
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
    /// let request = DoctorRequest::new([]).unwrap();
    /// let done = doctor(ports, call, &request, listener).unwrap();
    /// let Some(Outcome::Examined { settings, secrets }) = done.outcome else { panic!() };
    /// assert_eq!(settings[0].name, "environment");
    /// assert_eq!(settings[0].value, "prod");
    /// assert!(secrets.is_empty());
    /// # }) }
    /// ```
    pub fn doctor(DoctorRequest) is Doctor;

    /// Writes the models in their canonical form (MG-REQ-0699).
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
    /// let request = FmtRequest::new([]).unwrap();
    /// let done = fmt(ports, call, &request, listener).unwrap();
    /// assert!(matches!(done.outcome, Some(Outcome::Formatted { .. })));
    /// # }) }
    /// ```
    pub fn fmt(FmtRequest) is Fmt;

    /// Checks the project and writes nothing (MG-REQ-1345).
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
    /// let request = ValidateRequest::new([]).unwrap();
    /// let done = validate(ports, call, &request, listener).unwrap();
    /// assert_eq!(done.exit_code, 0);
    /// # }) }
    /// ```
    pub fn validate(ValidateRequest) is Validate;

    /// Describes the commands to a program (MG-REQ-1348).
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
    /// let request = SchemaRequest::new([Argument::Flag("--all")]).unwrap();
    /// let done = schema(ports, call, &request, listener).unwrap();
    /// let Some(Outcome::Document(document)) = done.outcome else { panic!() };
    /// assert_eq!(document.value()["contract"], "mergus_cli");
    /// # }) }
    /// ```
    pub fn schema(SchemaRequest) is Schema;

    /// Says whether the Python of the Polars steps is there (MG-REQ-0683).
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
    /// let request = PythonStatusRequest::new([]).unwrap();
    /// let done = python_status(ports, call, &request, listener).unwrap();
    /// assert!(matches!(done.outcome, Some(Outcome::Result(_))));
    /// # }) }
    /// ```
    pub fn python_status(PythonStatusRequest) is PythonStatus;

    /// Installs the Python of the Polars steps (MG-REQ-0683).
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
    /// let request = PythonInstallRequest::new([]).unwrap();
    /// let done = python_install(ports, call, &request, listener).unwrap();
    /// assert!(matches!(done.outcome, Some(Outcome::Result(_))));
    /// # }) }
    /// ```
    pub fn python_install(PythonInstallRequest) is PythonInstall;

    /// Removes the Python of the Polars steps (MG-REQ-0683).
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
    /// let request = PythonRemoveRequest::new([]).unwrap();
    /// let done = python_remove(ports, call, &request, listener).unwrap();
    /// assert!(matches!(done.outcome, Some(Outcome::Result(_))));
    /// # }) }
    /// ```
    pub fn python_remove(PythonRemoveRequest) is PythonRemove;
}

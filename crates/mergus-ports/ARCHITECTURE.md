# mergus-ports architecture

## Main types

| Type | Role |
|---|---|
| `Clock` | Wall-clock `Timestamp`, monotonic `MonotonicTime`, sleeping |
| `FileSystem` | Read, write, remove, create and list local files and directories, remove a directory tree; stream a file with `open` (a `SeekRead`) and `create`; `entry` gives an `Entry`: its `EntryKind` (file, directory, symbolic link, other), size and modification time, a link not followed |
| `ObjectStore` | Get, put, delete and list objects by key |
| `Network` | HTTP requests (`HttpRequest`, `HttpResponse`), with a timeout (`http_within`), and TCP `Connection`s |
| `SourceConnector` | Opens a source as a `SourceReader` that yields batches of bytes |
| `Random` | Random numbers and bytes, and the bytes of a secret |
| `Process` | Runs a `ProcessCommand` and returns its `ProcessOutput` |
| `Environment` | Command-line arguments, current directory, environment variables, the user configuration and cache directories, and the host name |
| `PortError` | `NotFound`, `Failed`, `ExtensionUnavailable` (extension, host, cache directory), `PythonNotFound` (what was tried), `PythonSyntax` (message, line, column) or `TimedOut` (program, limit), among others, returned by every fallible call |
| `SqlText`, `sql!`, `quote_identifier`, `quote_qualified`, `quote_literal`, `quote_integer`, `quote_postgres_identifier` | The text of a statement, the only form the `Database` port takes (MG-REQ-0151): a constant with named parts that are such texts too; names and literals get in quoted by the quoting module alone (MG-REQ-0152); `SqlText::external` wraps the text Mergus did not write |
| `SqlParser` | Returns the tree DuckDB's `json_serialize_sql` gives for a SQL text, without executing it |
| `Python`, `PythonTree` | Returns the tree of a Python file without importing it: `PythonFunction`s with `PythonParameter`s and `PythonReturn`s, `PythonImport`s and `PythonCall`s with their receiver `PythonSegment`s; `PythonTree::from_json` reads the document the interpreter prints. `run` runs a Python program with arguments in a working directory and returns a `ProcessOutput`; `converse` starts the program of a `Conversation` confined and lets a `Talk` speak with it over its pipes |
| `PythonInstaller`, `PythonVersions`, `PythonInstallError` | Creates a virtual environment with the recorded versions, asks an interpreter its versions, and opens it as a `Python`; the error names the host or the file that failed |
| `Database`, `DatabaseConnection` | Connects to a `DatabaseLocation`; runs `SqlText` with bound `SqlValue`s, returns, streams (`query_arrow_each`, DuckDB's streaming execution in the real port) and appends Arrow `RecordBatch`es, attaches a `DuckLakeCatalog`, a DuckDB file or a `PostgresSource` read-only, detaches them, loads an `Extension` and lists each `LoadedExtension` with its version; `connect_files` opens an in-memory connection whose `allowed_directories` is one location, with external access off and the configuration locked (MG-REQ-0454). The real port has `icu` in the binary and opens every session with the time zone UTC and the Gregorian calendar, whatever the machine has (MG-REQ-0605) |
| `types` | The one table of the types a run carries (MG-REQ-0604): the Arrow type of each DuckDB type, the type that holds one a run carries as another, and the change of the SQL that solves one it refuses |
| `Keychain` | Get, set and delete operating system keychain entries by service and account |
| `real::*` | `RealClock`, `RealDatabase`, `RealEnvironment`, `RealFileSystem`, `RealKeychain`, `RealNetwork`, `RealProcess`, `RealPython`, `RealPythonInstaller`, `RealRandom`, `RealSqlParser` (feature `real`) |

Every trait is `Send + Sync` and takes `&self`, so one value can be shared behind an `Arc`.

## Data flow

1. The wiring crate (`mergus-runtime`, `mergus-cli`, `mergus-py`) creates the real ports;
   tests and the simulator create the ports of `mergus-sim`.
2. It passes them, as constructor or context arguments, to the crates that need them.
3. Those crates call the traits only; they never name an implementation.
4. `RealPython::locate` takes the `[python] interpreter` setting, else `<root>/.venv`, else
   `python3` on the given search path (`python` too on Windows), skipping empty files such as
   the Store's alias. `parse` runs it with
   `-B -I -S -c` and the script `src/real/python_tree.py` (`include_str!`), writes the source to
   its standard input, clears the inherited environment and sets only the one given. A
   call that runs longer than `PYTHON_TIMEOUT` (60 s) kills the child and fails with
   `TimedOut`. The script walks the tree without recursion, parses with `ast` and prints the
   JSON tree, which `PythonTree::from_json` reads. `run` starts the same interpreter with
   `-B -I -S -c <script> <args>`, the given working directory, the same environment and an
   empty standard input, reads both outputs on their own threads and waits for the child
   with no time limit.
   `converse` (`src/real/confinement/`) first runs `python_paths.py` with `run`: it prints the
   program that is Python itself, the directories of its packages and what it reads to run.
   `mergus_confinement::spawn` starts that program with these paths and the working directory
   alone. One thread keeps the last 64 KiB of the child's standard error, one looks at the
   cancel token, and the caller's thread runs the `Talk`. When it returns, the pipes close and
   the child is waited for; when it fails or the token is set, the child is killed. The
   environment that `RealPythonInstaller` made is the only one whose permissions change
   (MG-REQ-0688.7).
5. `RealPythonInstaller::install` downloads the `uv` archive of the platform with
   `RealNetwork`, following HTTPS redirects, compares its SHA-256 with the one of
   `python_pins`, and unpacks the program. It then runs `uv` with a cleared environment to
   install Python under the environment's `base/`, create the virtual environment, and install
   `polars` with `--require-hashes`, wheels only. `versions` runs an interpreter with the same
   options as `RealPython`. The caller of `mergus-cli` never uses the search of
   `RealPython::locate`: it names the interpreter.

## Dependencies

- `thiserror`: derives `PortError`.
- `serde` (with `derive`) and `serde_json`: read and write the JSON tree of the `Python`
  port, and compare trees as JSON values in tests.
- `arrow` (default features off): the record batches of the `Database` port, at the version
  `duckdb` uses.
- `duckdb` (feature `real` only; features `bundled`, `json`, `appender-arrow` and
  `parquet`, default features off): the in-memory DuckDB of `RealSqlParser` (MG-REQ-0193)
  and the DuckDB of `RealDatabase` (MG-REQ-0194), whose cache is `mergus/` under the user
  cache directory or the one `caching_in` is given. Bundles DuckDB v2.0.1, which supports
  DuckLake, with Parquet linked in so DuckLake can write its data files.
- `mergus-confinement` (feature `real` only): starts the child of a Polars model confined by
  the operating system. Its `unsafe` stays there: this crate needs none.
- `keyring` 3 (feature `real` only; default features off): `RealKeychain` on Keychain
  Services, Credential Manager and the Secret Service through `dbus`, with libdbus built from
  source (`vendored`) and pure-Rust cryptography, so no system library is needed to build.
  It is the only crate allowed to depend on `keyring` (MG-REQ-0126.7).
- `reqwest` 0.12 (feature `real` only; default features off, `blocking` and
  `rustls-tls-native-roots`): `RealNetwork`, HTTPS through rustls with ring and the system's
  root certificates, a timeout per request and no redirect followed (MG-REQ-1124.4). It is the
  only crate allowed to depend on `reqwest` (MG-REQ-0126.7).
- `sha2` (feature `real` only): the SHA-256 of the downloaded `uv` archive.
- `flate2` and `tar` (feature `real` only; `tar` with default features off): unpack `uv` from
  its `.tar.gz`, or from the `.zip` of Windows (MG-REQ-0681.2).
- `gethostname` (feature `real` only): the host name of `RealEnvironment::host_name`, through
  `rustix` on Unix and the Windows API, so this crate needs no `unsafe` (MG-REQ-1055.1).
- The standard library, used directly only in `src/real/`, which allows Clippy's
  `disallowed_methods` and `disallowed_types` with a written reason (MG-REQ-0130).
- A dev-dependency on itself with the feature `real`, so `cargo test` runs the tests of the
  real implementations. Dev-dependencies are not linked into other crates.

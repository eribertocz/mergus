# mergus-repo

Read this repository, its files, crates and tests, for the checks of `xtask`.

## What it does

- Finds the root of the workspace, its members and their files (`workspace`), and reads what
  `cargo metadata` says of them (`metadata`).
- Runs Cargo and Git, and reads what they print (`cargo`, `revision`).
- Reads the text of a file as what it is: the tokens of Rust (`lexer`), a JSON document (`json`)
  and the YAML that the workflows use (`yaml`).
- Gives every reader and every check one error, `Failure`, which prints its message as it is.

## What it does not

- It judges nothing: a check, its messages and its limits are in `xtask`.
- No other member depends on it (MG-REQ-0126.8), and nothing of it is in the `mergus` binary.
- Its readers cover what this repository holds. They are no general parsers of Rust, JSON or YAML.

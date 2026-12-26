# mergus-repo architecture

## Main types

| Type | Role |
|---|---|
| `failure::Failure` | The error of every reader and every check: one message |
| `workspace::Member` | A crate of the workspace, by its name and its directory |
| `metadata::Workspace` | The members and their dependencies, as `cargo metadata` gives them |
| `lexer::Token` | A token of a Rust source, with its kind and its line |
| `json::Json`, `yaml::Node` | A value of a JSON document, a node of a YAML one |
| `revision::Ran` | How a program ended and what it printed |

## Data flow

1. A check of `xtask` asks `workspace::root()` for the root and `workspace::members` for the
   crates, or `metadata::read` when it needs their dependencies.
2. It reads each file with `workspace::read`, and gives the text to `lexer`, `json` or `yaml`.
3. A check that compares with an older commit reads it with `revision`, which runs Git.
4. What cannot be read is a `Failure` that names the file, relative to the root.

The tests share `tests/support/mod.rs`, which makes folders and Git repositories; the tests of
`xtask` include the same file.

## Dependencies

- The standard library only. `cargo` and `git` run as child processes.

# mergus-http architecture

## Main types

| Type | Role |
|---|---|
| `File` | A file of the UI: its path and its bytes |

## Data flow

1. `just ui` writes `ui/dist/`.
2. `build.rs` joins those files, sorted by path, in one block, each after a line with its path and
   a line with its length, and writes a table of where each one starts and ends.
3. The crate embeds the block and the table. `files` and `file` give parts of the block, which is
   never copied.
4. `cargo xtask ui-embedded --binary <file>` writes the block again from `ui/dist/` and looks for
   it in a release binary: a binary with no files, or with others, does not hold it.

## Dependencies

- The standard library only.

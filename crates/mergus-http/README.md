# mergus-http

The Mergus HTTP API and UI files; maps requests onto the command API (phase 0.10).

## What it does

- Holds the files of `ui/dist/` inside the program, so that the UI works with no internet and no
  other program installed (MG-REQ-1436).
- Gives each file by its path from the root of the UI (`files`, `file`), and says whether the UI
  was there when the crate was built (`IS_BUILT`).
- Without `ui/dist/`, holds one page that says how to build it. Rust alone builds the crate:
  `just ui` is the only step that needs Node.

## What it does not

- It serves nothing yet: the server comes with `mergus ui`.
- It builds no file of the UI and changes none: their names, sizes and hashes are checked by
  `cargo xtask ui-embedded`.

# mergus-cli architecture

## Main types

| Item | Role |
|---|---|
| `run::run` | Gives the words of the command line to `mergus_runtime::perform` and returns the exit code |
| `person::Stdin` | Who answers what a command asks: a line of the terminal, a hidden line for a secret, or all of standard input |
| `terminal::Terminal` | What hears a command: events on standard output with `--json`, text and errors otherwise |
| `terminal::Style`, `mode` | The output mode (interactive, plain, events), colors and verbosity |
| `text::of_outcome` | What a command made, as text for a person |
| `layout::render` | One error in the layout of MG-REQ-1322, with or without colors |
| `idempotency::Tee` | The copy of the output that the record of an idempotency key keeps |

## Data flow

1. `main` takes the ports of this machine from `mergus_runtime::on_this_machine`, sets the two
   cancel tokens on Ctrl-C and calls `run::run` with standard output and standard error, which
   refuse a secret value the command read (MG-REQ-0145). Tests call it with the ports of
   `mergus-sim` and buffers.
2. `run` chooses the style from the words of the command line, from whether standard output is a
   terminal and from `TERM` and `NO_COLOR`, then passes the words on. The command API reads and
   checks them, and decides everything about the command.
3. `Terminal` hears each `Message` in order. With `--json` it prints the events, or the document
   of a command that prints one document alone, and the log lines on standard error. Otherwise it
   prints what the command made on standard output, and its errors, notes and questions on
   standard error. `--quiet` keeps only the errors; `--verbose` adds one line per stage.
4. An output that cannot be written is an internal error, `MG-1304`, exit code 10.

The files of `errors/`, the catalog of every `MG-####` code, ship with the binary; the command API
reads them. The `[[bin]] name` in `Cargo.toml` is the only other place that spells the product
name: Cargo cannot read a Rust constant. A unit test checks that it equals
`mergus_contracts::names::BINARY`.

## Dependencies

- `mergus-runtime`: every command (MG-REQ-0116).
- `mergus-http`: the server of `mergus ui`, which `main` gives to the command API and nothing else
  calls (MG-REQ-0116.3).
- `mergus-contracts`: the documents and the types of the results it shows, and the product name.
- `mergus-ports`: the variables that choose the output mode.
- `rpassword`: reads the line typed on a terminal without echo.
- `ctrlc`: Ctrl-C sets the cancel token instead of ending the process (MG-REQ-0710.4).
- `serde_json`: the documents.

The `boundaries` check refuses any other member of the workspace (MG-REQ-0126.9). The tests also
use the crates whose files and documents they read, as dev-dependencies.

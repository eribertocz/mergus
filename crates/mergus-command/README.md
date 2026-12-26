# mergus-command

The table of every command: its options, its help and how a request is read.

## What it does

- Defines every command once: its name, its arguments, what each is for, its exit codes and
  whether it journals, needs state or takes `--dry-run` (MG-REQ-0263, MG-REQ-1348).
- Reads the words of a command line against that table, and refuses a wrong one with `MG-1301`
  and the valid word to use (MG-REQ-0297, MG-REQ-0359).
- Writes the arguments of a request as words, where a value never becomes an option
  (MG-REQ-1405).
- Writes the help of the binary and of each command from the same table (MG-REQ-1356).

## What it does not

- It runs no command and touches no port: `mergus-runtime` does.
- It has no command of a crate above it: an edge calls `mergus-runtime`.

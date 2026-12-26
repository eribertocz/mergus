# mergus-command architecture

## Main types

| Item | Role |
|---|---|
| `Command` | A command the binary runs, with what the table says of it |
| `table` | The table: the names of the options, and the arguments of every command |
| `args::parse`, `args::Invocation` | The words of a command line, read against the table |
| `args::help`, `args::wants_version` | What the words ask for before a command is read |
| `Argument`, `request::checked` | The arguments of a request, and the command line they are |
| `Presentation`, `Verbosity` | How the words ask an edge to show the command |
| `UsageError` | Why a command line is refused, with its code and its hint |

## Data flow

1. A request gives its `Argument`s to `request::checked`, which writes each as one word, or an
   edge gives the words themselves.
2. `args::parse` finds the command in the words, reads its options and its positional
   arguments, and checks each value (`values`) and which arguments go together.
3. The caller reads the `Invocation` by the names of `table`.

## Dependencies

- `mergus-contracts`: the name of the binary, and the reading of an RFC 3339 time.
- `mergus-project`: `prod`, the closest name of a wrong word, and the form of a wall time.
- `thiserror`: `UsageError`.
- Dev-dependencies only: `insta`, the snapshot of the whole help, and `proptest`, the requests
  that are written and read back.

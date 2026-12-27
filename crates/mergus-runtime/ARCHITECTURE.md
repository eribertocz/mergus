# mergus-runtime architecture

## Main types

| Item | Role |
|---|---|
| One function per command, such as `status` | The command: ports, call, request and listener in; `Done` or `Stopped` out |
| `perform` | The same, for an edge whose caller names the command in words |
| One request per command, such as `StatusRequest` | The checked arguments of the command, made with `new`; `words` is its command line |
| `Argument` | A positional value, an option with its value, or a flag; a value never becomes an option |
| `Ports`, `on_this_machine` | The ports a command uses, and those of this machine |
| `Call` | What one call has of its own: its two cancel tokens and the person who answers |
| `Person`, `Asked`, `Answer` | Who answers a question, what is asked, and the answer |
| `Interface`, `Listening` | The server of `ui`, given by the edge, and that server once it listens |
| `Offer`, `LiveEvent`, `ActionRequest`, `Served` | What `ui` and its server tell each other: a way in, an event, a thing to do, a request answered |
| `Listener`, `Message`, `Transcript` | Who hears the command, what it hears, and what an idempotency key keeps |
| `Presentation`, `Verbosity` | How the words of a command line ask an edge to show the command |
| `Outcome` | What a command made: a contract document, or a typed value |
| `Done`, `Stopped` | How a command ended: its run, exit code, outcome and diagnostics |
| `UsageError` | Why a command line is refused, always `MG-1301` |
| `commands` | The commands themselves, and what they share; private |

## Data flow

1. An edge makes the request of a command. A wrong option is a `CommandError`, `MG-1301`.
2. The function gives its words to `commands::cycle::perform`, the only way in. It finds the
   project (`--project-file`, or the current directory upwards) and, with an idempotency key,
   claims it or answers with the kept result.
3. It stops when the state of the project is of another version (MG-REQ-1541), opens the
   journal of a command that has one, and says `run_started`. `Output::started` is the only
   place that writes the arguments of an event.
4. It performs the command, which reports to `Output`. `Output` numbers each event, checks it
   with `mergus_contracts::validate_event`, journals it, and only then gives it to the
   listener.
5. The diagnostics follow, grouped by file (MG-REQ-1323); the exit code is the highest of
   theirs. `run_finished` is the last event.
6. The caller gets `Done` when the exit code is 0, `Stopped` otherwise.

A listener that fails stops the work of the command with an internal error, `MG-1304`, not its
finalizer: the journal gets every event until `run_finished`, the audit log its entry, and the
locks, the lease and the scratch directory are freed. What was published stays published.

`mergus ui` is a command that lasts. The thread of the command says the address, waits for Enter
or Ctrl-C and writes the log lines of the requests. Another looks ten times a second at the
journals and at `ops.duckdb`, and twice a second at the files of the project, and tells the pages.
A third starts the runs that pages ask for, answers with their `run_id` and closes the way in once
its token is used or a minute old. The private files of all this are in `.mergus/work/ui/`.

## Dependencies

- `mergus-contracts`: the events and documents, and their validation.
- `mergus-command`: the table of the commands, and the reading of their arguments.
- `mergus-ports`: every effect of a command; `real` for the machine it runs on.
- `mergus-cycle`, `mergus-schedule`, `mergus-publish`, `mergus-load`, `mergus-upkeep`: the work
  of the commands.
- `mergus-project`, `mergus-plan`, `mergus-source`, `mergus-quality`: the checks and types of a
  project.
- `mergus-ops`: the journal, the log, the health of the tables and the alerts.
- `mergus-security`: the secrets, the witness of the values read and the audit chain.
- `mergus-catalog`, `mergus-adapter-ducklake`: the manifests and the storage of each zone.
- `mergus-engine-polars`: the environment of the Python of a project.
- `serde_json`, `thiserror`: the documents, and `CommandError`.

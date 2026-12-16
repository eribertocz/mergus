# 0133 · How irreversible actions confirm, and what run status prints

- Status: accepted
- Date: 2026-12-16
- Context for: MG-REQ-1307, MG-REQ-1316, MG-REQ-1102, #743, #665. Completes decisions 0014 and 0102.

## Context
MG-REQ-1307 asked for a typed confirmation and `--yes` but gave no code, no text, no place for
the question and no answer to a wrong name. MG-REQ-1316 gave `run status` no document, no
status names, no way to tell a running run from a crashed one, no timeout default and a name
that clashes with a model called `status`. MG-REQ-1102.4 loaded every other journal at the
start of a command, so a second command of the same project could load a run still writing
its journal and record it as crashed.

## Decision
- The question appears only when standard input and standard error are terminals and
  `--json` is absent. An agent never gets a question: without `--yes` it gets `MG-1317` and,
  in `next`, the same command with `--yes`. A wrong or empty answer is `MG-1318`.
- The question shows the command's own `--dry-run` text, on standard error, so standard output
  stays the result. The user types the environment name, which cannot be answered by habit
  as `y` can.
- `--yes` is left out of the idempotency hash, and a refused call keeps nothing under its key,
  so the same key works on the retry with `--yes`.
- Each command that writes a journal holds `journal/<run_id>.lock` while it runs. An
  operating-system lock is released by a crash, so a lock that can be taken means the
  command is gone. `run status` and the journal recovery of MG-REQ-1102.4 use the same test.
- `run status` prints one versioned document, `mergus_run_status`, with the run report once
  the run ended. The report is a contract that is kept after the journal is loaded and
  deleted, and the `run_finished` event is not.
- `run status <run_id>` is the command only when the argument has the form of a `run_id`.
  A model named `status` still runs with `mergus run status`.
- `--timeout` defaults to `10m`: an agent's own call then ends in bounded time, and it calls
  again to keep waiting.

## Alternatives rejected
- `y/N` questions: a habit answers them; typing the name is what MG-REQ-1307 asked for.
- Questions in `--json` mode when a terminal exists: an agent in a terminal would hang.
- An event stream for `run status`: MG-REQ-0260 makes it end with its own `run_finished`,
  which an agent would confuse with the observed run's.
- The run lock of MG-REQ-0503.3: it lies under the project folder, while the ops directory
  can be shared by other copies of the project (MG-REQ-0278.1).
- A `--env` option: a `run_id` is unique in the project's ops directory.
- An unlimited default wait: one lost run would hang an agent.

## Consequences
- #665 adds `MG-1316` (unknown run), `MG-1317` (confirmation required) and `MG-1318` (the
  answer does not match), `schemas/mergus_run_status/v1/`, `--yes` on `promote` and
  `rollback`, and the journal lock of MG-REQ-1102.6.

---
id: cli-confirmation
title: Irreversible actions confirm
crate: mergus-cli
phase: "0.8"
status: draft
depends_on: [cli-commands, cli-idempotency, contracts-events]
---

# Confirmation

An irreversible action shows what it will change and asks the user to type the environment
name. An agent uses `--json` and `--yes` and never sees a question.

### MG-REQ-1307 · Irreversible actions confirm

`promote --to prod` and `rollback` MUST show what will change and ask the user to type the
environment name. Without a terminal they MUST require `--yes`, else exit 1 explaining how to
continue. Both MUST support `--dry-run`. A later irreversible command (`forget`, `restore`,
`secret rotate --pii`) confirms the same way from the rule that adds it, which names the word
the user types:

1. MG-REQ-1307.1: the question point is after the checks that can stop the command without
   a change, such as MG-REQ-1222 and MG-REQ-1226.1 and .2, and before its first change. There
   the command asks only when standard input and standard error are both terminals and
   `--json` is not given. `--dry-run` neither asks nor requires `--yes`, and neither does a
   call that MG-REQ-1313.1 answers from its key.
2. MG-REQ-1307.2: when it asks, it writes to standard error the lines `Environment:
   <environment>`, the environment that changes, and `Current manifest: <id> (published
   <published_at>)`, that environment's current manifest, or `Current manifest: none` when it
   never published. `rollback` then writes `Back to:
   <id> (published <published_at>)`, the manifest of MG-REQ-1226.1. `promote --to prod`
   writes `Source: <environment> <id>`, the source environment and its current manifest,
   `Tables: <n>`, the tables of that manifest, and either `Instant: prod did not move` or
   `Re-plan: <n> models run before publication`, the steps of the re-plan that are not
   `skip`. Last comes the question `Type <environment> to continue: `. It reads one line from
   standard input. The answer matches when, without its line ending, it equals the
   environment name exactly.
3. MG-REQ-1307.3: an answer that does not match, an empty answer and the end of input stop
   the command with `MG-1318` ("The confirmation does not match"), exit code 1, before any
   change. Ctrl-C ends the question at once and cancels the command as MG-REQ-0708 says,
   exit code 7.
4. MG-REQ-1307.4: when, at the question point, the command does not ask and `--yes` is not
   given, it stops with `MG-1317` ("Confirmation required"), exit code 1, before any change.
   Its hint says that the action cannot be undone, that an agent asks its user first, and to
   run the command again with `--yes`. Its `next` is the same command line with `--yes`.
5. MG-REQ-1307.5: `--yes` is a flag of `promote` and `rollback` in `mergus_cli`
   (MG-REQ-1348). With `--yes` the command does not ask. `--yes` is not compared by
   MG-REQ-1313.1, and a call stopped by `MG-1317` or `MG-1318` keeps no result under its key
   (MG-REQ-1313.3).
6. MG-REQ-1307.6: a stop by `MG-1317` or `MG-1318` is a failed run of the command, as any
   other stop: with `--json` its output ends with its `diagnostic` and `run_finished`
   (MG-REQ-0261.1), and it is recorded as a failed run in its journal, report and
   `ops.runs` (MG-REQ-1102.1, MG-REQ-1106.1), so a refused action leaves a trace.

- Kind: behavior
- Verify: test `mg_req_1307_irreversible_actions_confirm`
- Phase: 0.8
- Decision: 0102, 0133

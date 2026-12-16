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
name. An agent or a script never sees a question: it passes `--yes`.

### MG-REQ-1307 · Irreversible actions confirm

`promote --to prod`, `rollback`, `forget`, `restore` and `secret rotate --pii` MUST show what
will change and ask the user to type the environment name. Without a terminal they MUST
require `--yes`, else exit 1 explaining how to continue. All of them MUST support
`--dry-run`:

1. MG-REQ-1307.1: the command asks only when standard input and standard error are both
   terminals and `--json` is not given. It asks after the checks that can stop it without a
   change, such as MG-REQ-1226.1 and .2, and before its first change. `--dry-run` never asks,
   and neither does a call that MG-REQ-1313.1 answers from its key.
2. MG-REQ-1307.2: it writes to standard error the text its `--dry-run` prints without
   `--json`, then the question `Type <environment> to continue: `, where `<environment>` is
   the environment that changes. It reads one line from standard input. The answer matches
   when, without its line ending, it equals the environment name exactly.
3. MG-REQ-1307.3: an answer that does not match, an empty answer and the end of input stop
   the command with `MG-1318`, exit code 1, before any change. Interrupting the question
   cancels the command as MG-REQ-0262 says, exit code 7.
4. MG-REQ-1307.4: when the command does not ask and `--yes` is not given, it stops with
   `MG-1317`, exit code 1, before any change. Its hint says to run the command again with
   `--yes`, and its `next` is the same command line with `--yes` added.
5. MG-REQ-1307.5: `--yes` is a flag of each of these commands in `mergus_cli`
   (MG-REQ-1348). With `--yes` the command does not ask. `--yes` is not one of the arguments
   compared by MG-REQ-1313.1, and a call stopped by `MG-1317` or `MG-1318` keeps no result
   under its key: the claim is released as MG-REQ-1313.3 says.
6. MG-REQ-1307.6: a stop by `MG-1317` or `MG-1318` is a failed run of the command: with
   `--json` it prints `run_started`, its `diagnostic` and `run_finished` (MG-REQ-0261.1), and
   the command writes its journal and report as a failed run (MG-REQ-1102.1, MG-REQ-1106.1).
7. MG-REQ-1307.7: each command of this rule confirms from the phase that adds the command:
   `promote --to prod` and `rollback` from 0.8, the others with their own issues.

- Kind: behavior
- Verify: test `mg_req_1307_irreversible_actions_confirm`
- Phase: 0.8
- Decision: 0102, 0133

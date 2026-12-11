# 0095 · Run report, actor and audit log

- Status: accepted
- Date: 2026-12-11
- Context for: phase 0.7 (`observability/journal.md` MG-REQ-1106 to 1108,
  `security/protection.md` MG-REQ-1054, MG-REQ-1055), #586, #587, #610, #611

## Context
The run report had contents but no place, form or field names. The audit chain named a
"journal" whose files MG-REQ-1102 deletes after loading, and `audit verify` had no output,
codes or exit code. The CLI actor's `id` had no exact form, and the audited actions listed
commands that do not exist yet.

## Decision
1. **Run report** is a file per run in the ops directory and a new contract,
   `mergus_run_report` 1.0.0, so tools and the UI can read it. It holds counts, never row values.
2. **Audit log** is a separate append-only file, `audit.jsonl`, chained by the SHA-256 of each
   previous line, never loaded nor expired: run journals stay disposable, and the chain
   survives retention. `audit verify` reports every break (`MG-1015` audit, `MG-1016`
   manifests) and ends with exit code 6.
3. **Actor id** is the system's account name, with `uid:` or `sid:` fallbacks, so a run always
   has one.
4. **Scope by existence.** Only `run` and `backfill` are audited now; each later command adds
   its own entry. The trigger actor comes with triggers; the identity with phase 0.11.
5. **Issue split.** MG-REQ-1107 moves from #586 to #587, which builds the audit log.

## Consequences
- #586 covers MG-REQ-1106 and MG-REQ-1108, and adds `schemas/mergus_run_report/`.
- #587 covers MG-REQ-1054, MG-REQ-1055 and MG-REQ-1107, in `mergus-ops` and `mergus-cli`, with
  the codes `MG-1015` and `MG-1016`.

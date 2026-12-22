---
id: contracts-events
title: The --json event stream and exit codes
crate: mergus-cli
phase: "0.2"
status: draft
depends_on: [contracts-overview]
---

# Events and exit codes

## 1. Event stream

With `--json`, every command prints NDJSON events to standard output, one JSON object per
line, valid against the `mergus_events` contract (MG-REQ-0295). Standard error then holds only
log lines (MG-REQ-1128); without `--json`, human diagnostics go there.

| Event `type` | Emitted when | Required fields besides the common ones |
|---|---|---|
| `run_started` | A command starts | `command`, `arguments`, `environment` |
| `plan_ready` | The plan is computed | `steps[]` with model, action, reason |
| `step_started` | A step starts | `step_id`, `model`, `engine` |
| `step_finished` | A step ends | `step_id`, `status`, `rows`, `bytes`, `duration_ms` |
| `diagnostic` | An error or warning is found | `code`, `severity`, `message`, `location`, `hint`; optional `next` (MG-REQ-1334) |
| `quality_result` | A test or check ends | `test`, `model`, `status`, `failing_rows` |
| `published` | The pointer moved | `environment`, `manifest_id` |
| `run_finished` | The command ends | `status`, `exit_code`, `duration_ms` |

Common fields of every event: `contract`, `contract_version`, `type`, `run_id`, `sequence`,
`timestamp`.

### MG-REQ-0260 · Events are a public contract

Except for the documents of MG-REQ-0261.1, `--json` output MUST contain only events valid
against the events schema, in increasing `sequence` order, and MUST end with exactly one
`run_finished`. `mergus schedule --json` prints the complete streams of the runs it starts,
one after the other, each such a stream (MG-REQ-0748.5).

- Kind: behavior
- Verify: test `mg_req_0260_json_output_is_valid_event_stream`

### MG-REQ-0261 · Nothing else on standard output

With `--json`, Mergus MUST NOT write anything to standard output that is not an event, except
the document of a command of MG-REQ-0261.1.

1. MG-REQ-0261.1: a command whose rule says that with `--json` it prints one document
   (`schema`, `status`, `lineage`, `audit --at`, `diff`, `migrate`, `rollback`, `schedule status`, `why`, `run status`) prints, when it succeeds,
   that document alone on standard output, on one line, and no event. When it stops on an
   error, it prints the events of any command instead: `run_started`, its `diagnostic` and
   `run_finished`. Its entry in `mergus_cli` (MG-REQ-1348) has `json` true, except `schema`,
   which prints its document with or without `--json`.

- Kind: behavior
- Verify: test `mg_req_0261_json_stdout_contains_only_events`
- Decision: 0127

### MG-REQ-0295 · The events schema

The events contract MUST be named `mergus_events`, live in `schemas/mergus_events/v1/` and
start at version `1.0.0`. Its schema is one closed object whose `type` is the enum of the
table; the fields the table requires for a type are optional in the schema and MUST be
checked by `mergus-contracts` before the event is emitted (MG-REQ-0203).

- Kind: behavior
- Verify: test `mg_req_0295_events_schema_and_required_fields`
- Phase: 0.2
- Decision: 0024

### MG-REQ-0296 · Formats of the common fields

1. MG-REQ-0296.1: `run_id`: 32 lowercase hexadecimal characters, not all zero (a W3C trace
   id), drawn once per command from the `Random` port.
2. MG-REQ-0296.2: `sequence`: an integer starting at 1 and growing by 1.
3. MG-REQ-0296.3: `timestamp`: RFC 3339 in UTC with milliseconds and `Z`
   (`2026-11-22T23:15:14.123Z`), from the `Clock` port.
4. MG-REQ-0296.4: `location`: an object with `file` (relative to the project root, with `/`),
   `line` and optional `column`, both counted from 1; absent when the cause has no location.
5. MG-REQ-0296.5: `environment`: `prod` until environments exist (`environments/`).

- Kind: behavior
- Verify: test `mg_req_0296_common_field_formats`
- Phase: 0.2
- Decision: 0024

### MG-REQ-0297 · Invalid command line

An unknown command, option or value MUST end with exit code 1 and a diagnostic naming the
closest valid word (MG-REQ-0359). When `--json` is among the arguments, the output MUST be that
`diagnostic` event and `run_finished`, without `run_started`.

- Kind: behavior
- Verify: test `mg_req_0297_invalid_command_line`
- Phase: 0.2
- Decision: 0024

## 2. Exit codes

| Code | Meaning | Retryable |
|---|---|---|
| 0 | Success | — |
| 1 | Project error: configuration, model, contract, or an invalid command line | No |
| 2 | Quality blocked the publication | No, until data or test changes |
| 3 | Source or storage unavailable (transient) | Yes |
| 4 | Publication conflict: another writer moved the pointer or holds the publisher lease (MG-REQ-0734) | Yes, after a new plan |
| 5 | Menura rejected the catalog (schema gate) | No |
| 6 | Security: permission, secret, undecided PII | No |
| 7 | Cancelled by the user (a run limit stops with 1, MG-REQ-0718.3) | Yes: a re-run resumes from its candidates |
| 10–19 | Internal error of Mergus, with a report for an issue | No |

### MG-REQ-0262 · Exit codes have fixed meanings

Every command MUST end with one of the exit codes of this table, and its `run_finished`
event MUST carry the same code and a `retryable` flag as stated here.

- Kind: behavior
- Verify: test `mg_req_0262_exit_code_matches_table`

### MG-REQ-0263 · The CLI describes itself

`mergus schema <command>` MUST print in JSON the arguments, types, allowed values and exit
codes of a command; `mergus schema --all` MUST print it for the whole CLI.

- Kind: behavior
- Verify: test `mg_req_0263_schema_describes_every_command`

### MG-REQ-0264 · Actor

Every event MAY carry `actor`, set only by the host or by the authenticated CLI, that names who
started the command: an object with `id`, `kind` (`person`, `agent` or `service`) and, when an
agent or a service acts for a person, `on_behalf_of` (that person's identifier). The format is
shared by every module of the ecosystem. It MUST be used only for
audit and MUST NOT change permissions, plans or results. An actor written in a project file,
an argument or a request body MUST NOT be trusted or recorded as the actor.

- Kind: behavior
- Verify: test `mg_req_0264_actor_changes_nothing_but_audit`
- Decision: 0008, 0014, 0015

MG-REQ-1108 says where the actor comes from; an `actor` found in an argument, an environment
variable or a project file is ignored.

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
| `run_finished` | The command ends | `status`, `exit_code`, `duration_ms`; optional `result` (MG-REQ-0265) |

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
   (`schema`, `status`, `lineage`, `audit --at`, `diff`, `fmt`, `migrate`, `rollback`, `schedule status`, `why`, `run status`) prints, when it succeeds,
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

### MG-REQ-0265 · A command's result travels in run_finished

From phase 0.9, with `--json`, the `run_finished` event of a command of the table MUST carry
`result`, an optional object of `mergus_events` 1.1.0 with exactly the member of that command.
It holds what the command prints for a person, as data:

| Command | Member | Content |
|---|---|---|
| `ls` | `models` | list of `name` and `reasons`, a list of texts (MG-REQ-1305) |
| `explain <code>` | `catalog` | `code` and `text`, the code's catalog file (MG-REQ-1352.3) |
| `explain <model>` | `model` | `name`, `identifier`, `file`, `inputs`, `read_by` and `options` (MG-REQ-1352.2) |
| `doctor` | `secrets` | list of `name` and `origin`: `environment`, `keychain`, `file` or `missing`; and `key`, the variable, the keychain entry or the path as written, absent when `missing` (MG-REQ-1004.1, MG-REQ-1008.4) |
| `plan` | `plan` | `plan_id`, `file`, `impacts`, `numbered`, and until phase 0.10 `raw_off` and optional `raw_retention` |
| `python status`, `install`, `remove` | `python` | `exists`, `path`, `polars_models`, and, when the environment exists, `python_version`, `polars_version` and `bytes` (MG-REQ-0683). From phase 0.10 `python status`, `list` and `use` give a list `pythons` with `path`, `version`, `chosen`, `serves` and `missing`, and `models` (MG-REQ-0627.6) |
| `preview` | `preview` | `model`, `step`, `columns`, `row_count`, `offset`, `untrusted_rows`, and until phase 0.10 `parameters` (MG-REQ-0680, MG-REQ-0697.3) |
| `ls --parameters` | `parameters` | list of `name`, `type`, `origin`, `read_by` and optional `value` and `description` (MG-REQ-0698), until phase 0.10 |

1. MG-REQ-0265.1: `result` is present whenever the command made its result, whatever the exit
   code, so `doctor` with a missing secret has both its `diagnostic` events and `result`. It is
   absent when the command stopped before, and in every other event and command. An empty
   list is written as `[]`; a member called optional here is absent when it has no value,
   and every other one is always present.
2. MG-REQ-0265.2: in `model`, `options` is a list, in the order the command prints, of `name`,
   `list` (whether the option holds a list) and `values`, each with `value`, the text printed
   for a person, `origin` (`file`, `convention` or `default`) and, for `file`, `location`, as
   MG-REQ-0296.4. A list option left at its empty default has `values` `[]`.
3. MG-REQ-0265.3: in `plan`, `file` is the plan's path relative to the project root, whose
   document has the steps and the stale models (MG-REQ-0717). `impacts` is a list of `source`,
   `table`, `text`, the line printed for a person, and optional `estimated_rows` and `index`,
   absent when unknown (MG-REQ-0432). `numbered` holds the lines of MG-REQ-0639.4, `raw_off`
   the names of the sources with `raw = false` (MG-REQ-0517.2), and `raw_retention` the text of
   MG-REQ-0516.2.
4. MG-REQ-0265.4: in `preview`, `columns` is a list of `name` and `type`, the DuckDB type.
   `untrusted_rows` is a list of rows, each a list with one cell per column, in their order. A
   cell is an object whose optional `text` is DuckDB's text of the value, absent for `NULL`.
   The name marks the values as data and never instructions (MG-REQ-0292). `row_count` counts
   every row of the step, not only the ones shown. `parameters` is a list of `name`, `value`
   and `origin`.
5. MG-REQ-0265.5: `type` of a parameter is its DuckDB type, its `value` the canonical JSON of
   MG-REQ-0696, and its `origin` one of `mergus`, `project.toml`, `environment <name>` and
   `--param`. `description` is present for a run parameter only, and `value` is absent for a
   run parameter in `ls --parameters`, whose value exists only in a run.
6. MG-REQ-0265.6: `result` is never written to a journal, a log or a run report, holds no secret
   value or part of one, and changes nothing without `--json`. No other event changes.
7. MG-REQ-0265.7: the schema defines every member of the table at 1.1.0, with examples of
   each. A later command whose rule says that with `--json` it emits its content as events
   adds its member to this table and to the schema, as a minor version (MG-REQ-0204).
8. MG-REQ-0265.8: in `secrets`, the `name` of a secret read from a file is `<source>.<key>`, as
   printed. The schema has `origin` as a text whose description lists the values, not as an
   `enum`, because a later version MAY read secrets from more places.

- Kind: behavior
- Verify: test `mg_req_0265_result_in_run_finished`
- Phase: 0.9
- Depends: MG-REQ-0204, MG-REQ-0260
- Decision: 0141, 0201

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

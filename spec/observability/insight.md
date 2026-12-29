---
id: observability-insight
title: Health status, lineage, audit in time, alerts and open standards
crate: mergus-ops
phase: "0.8"
status: draft
depends_on: [observability-journal]
---

# Insight

### MG-REQ-1121 · Health per table

`mergus status` MUST show each published table as healthy, warning or failing, combining
freshness, quality and last run, with the reason. The manifest MUST carry the state at
publication.

1. MG-REQ-1121.1: `mergus status [--env <name>] [--json]` reads the environment's current
   manifest and its `ops` tables and changes nothing. It lists every table of the manifest,
   sorted by name, with its state and reason, and exits 0 whatever the states. An environment
   that never published stops it with `MG-1206` (MG-REQ-1229).
2. MG-REQ-1121.2: a table is `failing` when the newest `ops.steps` row of its model, among the
   environment's runs that started after the manifest's run, has status `failed`; its reason is
   `last run <run_id> failed: <code>`, with the code of that run's error. Otherwise it is
   `warning` when it is in breach (MG-REQ-0732.1), reason `inputs last checked <time>, older
   than <fresh>`, `<time>` the oldest `started_at` of MG-REQ-0731.1 in RFC 3339 UTC (before
   phase 0.8: when now minus `freshness.data_as_of` exceeds `freshness.fresh`, reason `data as
   of <data_as_of>, older than <fresh>`), or when its `quality.status` is `warned`, reason `<n>
   tests warned`. Otherwise it is `healthy`, with no reason. Several reasons are joined by `; `
   in this order: last run, freshness, quality.
3. MG-REQ-1121.3: at publication, `health.status` (MG-REQ-0253.3) is `stale` under the
   freshness condition of .2 (MG-REQ-0259.3), else `degraded` when `quality.status` is
   `warned`, else `healthy`; `reason` is the text of .2. `mergus status` shows `stale` and
   `degraded` as `warning`; a manifest never holds `failing`, because a failed run publishes
   nothing.
4. MG-REQ-1121.4: with `--json` it prints one `mergus_status` 1.0.0 document
   (`schemas/mergus_status/v1/`): `contract`, `contract_version`, `environment`,
   `manifest_id`, `checked_at`, and `tables`, each {`name`, `state`, `reasons`}.
5. MG-REQ-1121.5: without `--json` it prints one line per table: its name padded with spaces
   to the longest name, two spaces and its state, then, when it has reasons, two spaces and
   the reasons joined by `; `.

- Kind: behavior
- Decision: 0105, 0127
- Verify: test `mg_req_1121_status_combines_three_signals`

### MG-REQ-1122 · Versioned lineage

`mergus lineage <table[.column]> --upstream|--downstream` MUST show the lineage with the
exact load or version each column came from. Column lineage is required for SQL steps in the
MVP; Polars steps have table lineage in the MVP and column lineage later.

1. MG-REQ-1122.1: the argument is a model name (MG-REQ-0305), with `.<column>` for one
   column. Exactly one of `--upstream` and `--downstream` is given, else the command line is
   invalid, exit code 1. An unknown model or column stops it with `MG-1102`, exit code 1,
   naming the closest name (MG-REQ-0359).
2. MG-REQ-1122.2: it reads the environment's current manifest (`--env`, MG-REQ-1206.3) and the
   `ops.lineage` rows of the run that published each model's entry, and follows them
   transitively to raw tables (upstream) or to the last models (downstream).
3. MG-REQ-1122.3: each node gives its version: for a model, the `data_version` of its manifest
   entry; for a raw table, the `run_id`, `finished_at` and `rows` of the newest `ops.loads`
   row with status `succeeded` that the reading run itself wrote or that finished before it started.
4. MG-REQ-1122.4: a column of a model built by a Polars step is followed at table level: its
   node says `column lineage not available for Polars steps`, and the walk goes on through the
   step's input tables. From phase 0.10 the text is `column lineage not available for Python models`.
5. MG-REQ-1122.5: the human output is an indented tree. With `--json` it prints one
   `mergus_lineage` 1.0.0 document (`schemas/mergus_lineage/v1/`): `contract`,
   `contract_version`, `environment`, `manifest_id`, `direction`, `root`, `nodes` (each
   {`id`, `kind` `model` or `raw`, `name`, `column`, `version`, `note`}) and `edges` (each
   {`from`, `to`}), sorted by `id`.
6. MG-REQ-1122.6: every run writes the `ops.lineage` rows of each model it computes or publishes,
   and of the unpublished models a published one reads, computed or not, so the run of a manifest
   entry is enough for point 2: one per column and input column its parse gives, or one without
   columns per input table when it gives none.

- Kind: behavior
- Decision: 0105, 0163, 0164, 0189
- Verify: test `mg_req_1122_lineage_with_versions`

### MG-REQ-1129 · Lineage says how far it can be trusted

The lineage of every table that a model makes MUST be complete, partial or none, and Mergus MUST say it whenever it is not complete, with the cause:

1. MG-REQ-1129.1: complete: every table it comes from is known, back to raw, and only through SQL.
2. MG-REQ-1129.2: partial: some way passes through a Python model, or some part does not come from raw, such as `VALUES`, `range` or, with `repeatable: false`, a file.
   Mergus knows which tables a Python model received, and not what it did with them.
3. MG-REQ-1129.3: none: nothing at all comes from raw, whatever it is made with; it goes before partial. It is published as any other: Mergus shows it and stops nothing.
4. MG-REQ-1129.4: the state goes on to what reads the table: with one input that is partial, or that is none beside others that are not, it is partial.
5. MG-REQ-1129.5: the cause is one sentence that names the model and the line, such as "`gold.forecast` passes through Python: Mergus
   knows the tables it was given, and not what else it read" or, for none, "`gold.forecast` uses no table of raw: its lineage is not guaranteed". `lineage`, `status`, `plan`, the
   published catalog and the map say it: as the members `lineage` (`complete`, `partial`, `none`) and `lineage_cause` of a table entry of the manifest, optional, in
   its next minor version, and the same two in the documents of `lineage` and `status`.
6. MG-REQ-1129.6: it is about where the data comes from, never about whether the code or the data is right: the person answers for those.

- Kind: behavior
- Verify: test `mg_req_1129_lineage_state_and_cause`
- Phase: 0.10
- Depends: MG-REQ-0606, MG-REQ-0610, MG-REQ-1122
- Decision: 0200, 0201

### MG-REQ-1123 · Audit in time

`mergus audit <table> --at <time>` MUST state which manifest, version, quality and source
loads the table had at that time, within retention.

1. MG-REQ-1123.1: `verify` stays the subcommand of `audit verify`; `--at` is required here,
   so `audit verify --at <time>` audits a table named `verify`. `<time>` is RFC 3339 with an
   offset; any other text is an invalid command line, exit code 1.
2. MG-REQ-1123.2: the manifest at `<time>` is the one the pointer named then. The pointer moves
   at each manifest's `published_at` to that manifest, and at each withdrawn marker's
   `withdrawn_at` to its `replaced_by` (MG-REQ-0256); the last move at or before `<time>`,
   among the environment's manifests, names it. With no move by then, or a manifest that does
   not name the table, the command stops with `MG-1103`, exit code 1.
3. MG-REQ-1123.3: it prints that manifest's `manifest_id`, `published_at` and whether it was
   withdrawn later; the table's entry (`physical`, `data_version`, `freshness`, `quality`,
   `health`); the `ops.quality` rows of the manifest's run for the model; and the source
   loads, as in MG-REQ-1122.3, of the raw tables upstream of the model in that run.
4. MG-REQ-1123.4: `ops` rows removed by retention (MG-REQ-1104) are not invented: the output
   says `not retained` for quality and loads when the manifest's run has no `ops.runs` row.
5. MG-REQ-1123.5: with `--json` it prints one `mergus_audit_at` 1.0.0 document
   (`schemas/mergus_audit_at/v1/`) with the members of .3 and a boolean `retained`.

- Kind: behavior
- Decision: 0105
- Verify: test `mg_req_1123_audit_at_time`

### MG-REQ-1124 · Alert types and channel

Mergus MUST alert on: failed run, publication blocked by quality, freshness breach, volume
anomaly, emergency brake, abnormal duration. The MVP channel is an outgoing webhook.

1. MG-REQ-1124.1: the webhook is `[alerts] webhook`, a secret reference (MG-REQ-1001,
   MG-REQ-1008) to an HTTPS URL, with the optional `signing_key`, another secret reference,
   and from phase 0.10 the optional `format` (MG-REQ-1462.5).
   With no `[alerts]`, alerts are recorded in `ops` and sent nowhere. Environments named
   `dev` or starting with `dev-` record and send nothing. `mergus-project` validates the
   table with the `project.toml` schema: a missing `webhook` or a value that is not a secret
   reference is `MG-0305`, another key `MG-0304`, and the value is never printed. The
   webhook's host is a destination of `doctor --network` (MG-REQ-1762).
2. MG-REQ-1124.2: the kinds and when they open, checked at the end of each run, and for
   `freshness_breach` also at every tick of the scheduler (MG-REQ-0732.1): `run_failed`,
   the run exits with 1, 3, 5, 6 or 10 to 19, except 3 with `--retries-left` above 0
   (MG-REQ-0736.2); `quality_blocked`, it exits with 2;
   `freshness_breach`, a table of the current manifest is older than its `fresh`
   (MG-REQ-0732); `volume_anomaly`, a volume monitor of the run is `warned` (MG-REQ-0817.2);
   `abnormal_duration`, the run lasted more than twice the median `duration_ms` of the
   environment's last 10 succeeded runs, with at least 3 of them; `emergency_brake`, the
   schedule paused (MG-REQ-0737). Exit codes 0, 4 and 7 never alert by themselves.
3. MG-REQ-1124.3: a send is one `POST` of one `mergus_alert` 1.0.0 document
   (`schemas/mergus_alert/v1/`) as `application/json`, its body the canonical JSON of
   MG-REQ-0208: `contract`, `contract_version`, `incident_id`, `event` (`opened` or
   `resolved`), `kind`, `project`, `environment`, `run_id`, `root`, `code`, `cause`,
   `affected_tables`, `owner`, `opened_at` and `resolved_at`. With a signing key it carries
   `X-Mergus-Signature: sha256=<hex>`, the HMAC-SHA256 of the exact bytes sent. It carries no
   data value and no secret. Every member is required, except `owner`, absent when
   undeclared, and `resolved_at`, absent in an `opened` event (the schema subset has no
   null, `schemas/README.md`); no other member is allowed. All are strings except:
   `contract_version` an integer; `root` an object of `kind` (`model`, `table`,
   `environment` or `schedule`) and `name`; `affected_tables` an array of unique names in
   ascending UTF-8 byte order. `opened_at` and `resolved_at` are as `timestamp`
   (MG-REQ-0296.3). A document that fails its schema is not sent (MG-REQ-0203.1).
4. MG-REQ-1124.4: each attempt waits at most 10 seconds; a send is retried twice, after 1
   and 2 seconds, on a connection error, a timeout or a 5xx status, and a redirect is a
   failure. A failed send, an unresolved `webhook` or `signing_key` (nothing is then sent,
   never unsigned), a webhook that is not an `https://` URL, or an invalid document is the
   warning `MG-1104` (exit code 0, not retryable). It names only the reason, one of
   `secret not resolved`, `not https`, `invalid document`, `timeout`, `connection error`,
   `redirect` or `status <n>`, and the host when the URL is valid; never the URL or the
   client's message. The run is not changed and the event waits for a later check. The
   sends use the `Network` port (MG-REQ-0130). Delivery is at least once: a receiver drops
   an `incident_id` and `event` it already has.
5. MG-REQ-1124.5: a check is the end of a run, a scheduler tick, `schedule pause` or
   `schedule resume`. Each incident of the kinds of .2 is one `ops.incidents` row and one
   `ops.alerts` row, keyed by `incident_id` (`alert_id`), with the columns of section 2 of
   `contracts/ops-tables.md`: `environment`, `kind`, `code`, `affected_tables` and `owner`
   as in the document; `run_id` as MG-REQ-0732.1 and MG-REQ-0748.7 set it, else the run
   that opened it; `ops.alerts.model` the root's `name` for a model or table root, else
   null; `message` the `cause`. A check runs in three steps. First, one transaction looks up
   open keys, inserts the incidents it opens with `recipients` `[]`, and resolves, with
   `state` `resolved`, `resolved_at` and `recipients` `[]`, only rows still `open`. Second,
   outside any transaction and when `[alerts]` is declared, it sends the event of the
   current state of each incident of its environment whose `recipients` is `[]` and whose
   `opened_at` or `resolved_at` is less than 24 hours old, oldest first; it stops at the
   first send that fails, and after 30 seconds in all. Third, for each event sent, it sets
   `recipients` to `["webhook"]` where the `incident_id` and `state` still match.
6. MG-REQ-1124.6: at the end of a run the check runs in the finalizer before `run_finished`,
   so its `MG-1104` events come before it in the output and the journal. When the ops
   database is busy it is tried again for up to 10 seconds; then the decisions of the run
   are lost with the warning `MG-1101`. The scheduler's checks follow MG-REQ-0748.7, and
   there `MG-1104` is a log line (MG-REQ-1103) and a line on standard error, not an event.
   A crashed run opens no incident; the brake of MG-REQ-0737 counts it.
7. MG-REQ-1124.7: the kinds are decided from the run's own plan and results (a failed step,
   a blocking test, a volume monitor's `warned` result, the run's duration), the `ops.runs`
   history, and for `freshness_breach` the current manifest and the `fresh` targets
   (MG-REQ-0731.1). The root of MG-REQ-1125.1 uses the plan's model graph, or the current
   manifest's lineage at a tick.

- Kind: behavior
- Decision: 0105, 0134
- Verify: test `mg_req_1124_alert_types_sent_by_webhook`

### MG-REQ-1125 · One incident, one alert

Mergus MUST walk lineage up to the first failing point and send one alert with the probable
cause, grouping the alerts of affected tables and repeats into it. The alert carries the
model `owner` and MUST resolve itself when a later run passes.

1. MG-REQ-1125.1: the root of a failed or blocked run is each failing model none of whose
   upstream models failed in that run, of kind `model`; its `code` is that error's code and
   its `cause` that code's English catalog title, or `test <test> failed` for a blocking
   test, so no data value reaches it. The root of `freshness_breach` and `volume_anomaly`
   is the table (kind `table`), of `abnormal_duration` the environment (kind
   `environment`), and of `emergency_brake` the schedule (kind `schedule`, named by its
   environment), with the codes `MG-1105`, `MG-1106`, `MG-1107` and `MG-1108` and their
   English catalog titles as `cause`. These four codes have exit code 0, are not retryable,
   and list only rules of this area (MG-REQ-1335.3). `affected_tables` are the root and every
   table downstream of it that the run did not publish; for `freshness_breach`, the root and
   its downstream tables in the current manifest; `[]` for an environment or schedule root.
2. MG-REQ-1125.2: an incident is open per `environment`, `kind`, `ops.alerts.model` and
   `code`. A later check that finds the same key open changes nothing and sends nothing but
   the sends of MG-REQ-1124.5. `incident_id` is drawn from the `Random` port like `run_id`
   (MG-REQ-0296.1).
3. MG-REQ-1125.3: an open incident is resolved by the first later check of the environment
   in which its root model succeeds, its table is fresh again (also the scheduler's breach
   check, MG-REQ-0732.1), its monitor passes or a run lasts no longer than the limit of
   MG-REQ-1124.2; an `emergency_brake` incident by `mergus schedule resume`. The resolving
   transaction sets `recipients` to `[]`, and MG-REQ-1124.5 sends the `resolved` event.
4. MG-REQ-1125.4: `owner` is the root model's `owner` (MG-REQ-0183), absent from the document
   and null in the ops rows when undeclared.
   The incident is the `ops.incidents` row of the same id.

- Kind: behavior
- Decision: 0105, 0134
- Verify: test `mg_req_1125_alerts_grouped_by_root_cause`

### MG-REQ-1126 · OpenTelemetry

A run MUST be a trace and each stage, model and segment a span, following OpenTelemetry
semantic conventions. Export by OTLP or to local files is optional; when the destination
fails, the run continues and the journal keeps everything.

- Kind: behavior
- Verify: test `mg_req_1126_otel_trace_shape`
- Phase: 0.14

### MG-REQ-1127 · OpenLineage

Mergus MUST emit OpenLineage run events (start, complete, fail) with dataset schemas and
column lineage, to a file or an HTTP endpoint, only when configured.

- Kind: behavior
- Verify: test `mg_req_1127_openlineage_events`
- Phase: 0.14

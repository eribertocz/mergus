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
   row with status `succeeded` that finished before the reading run started.
4. MG-REQ-1122.4: a column of a model built by a Polars step is followed at table level: its
   node says `column lineage not available for Polars steps`, and the walk goes on through the
   step's input tables.
5. MG-REQ-1122.5: the human output is an indented tree. With `--json` it prints one
   `mergus_lineage` 1.0.0 document (`schemas/mergus_lineage/v1/`): `contract`,
   `contract_version`, `environment`, `manifest_id`, `direction`, `root`, `nodes` (each
   {`id`, `kind` `model` or `raw`, `name`, `column`, `version`, `note`}) and `edges` (each
   {`from`, `to`}), sorted by `id`.

- Kind: behavior
- Decision: 0105
- Verify: test `mg_req_1122_lineage_with_versions`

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

1. MG-REQ-1124.1: the webhook is `[alerts] webhook = "secret:<name>"` in `project.toml`, an
   HTTPS URL resolved as a secret (MG-REQ-1001), with the optional `signing_key =
   "secret:<name>"`. With no `[alerts]`, alerts are recorded in `ops` and sent nowhere. Runs
   of an environment named `dev` or starting with `dev-` never alert. `mergus-project` parses
   the table: `webhook` is required, and a value of `webhook` or `signing_key` that is not
   `secret:<name>`, or another key, is the validation error `MG-1109`, exit code 1.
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
   (`schemas/mergus_alert/v1/`) as `application/json`: `contract`, `contract_version`,
   `incident_id`, `event` (`opened` or `resolved`), `kind`, `project`, `environment`,
   `run_id`, `root`, `code`, `cause`, `affected_tables`, `owner`, `opened_at` and
   `resolved_at`. With a signing key it carries `X-Mergus-Signature: sha256=<hex>`, the
   HMAC-SHA256 of the body. It carries no data value and no secret. Every member is
   required and no other is allowed; all are strings except: `contract_version` an integer;
   `root` an object of `kind` (`model`, `table`, `run` or `schedule`) and `name` (the model
   or table name, the `run_id`, or the environment of the schedule); `affected_tables` an
   array of unique names in ascending order; `owner` a string or null. `run_id` is the run
   that opened the incident. `opened_at` and `resolved_at` are as `timestamp`
   (MG-REQ-0296.3); `resolved_at` is null in an `opened` event.
4. MG-REQ-1124.4: a send waits at most 10 seconds and is retried twice, after 1 and 2
   seconds, on a connection error or a 5xx status. When it still fails, or the webhook secret
   does not resolve or is not an `https://` URL, the run is not changed: it emits a
   `diagnostic` warning `MG-1104` (exit code 0) naming the reason, and the host only when the
   URL is valid, and the event waits for the next check. The sends use the `Network` port
   (MG-REQ-0130).
5. MG-REQ-1124.5: each incident is one `ops.incidents` row and one `ops.alerts` row, both
   keyed by `incident_id` (`alert_id`), written when it opens and updated when it is
   resolved: `state` `resolved` and `resolved_at` set. `run_id` is the run that opened it,
   `affected_tables` as in the document, `ops.alerts.model` the root's `name` when the root
   is a model or a table, else null, and `message` the `cause`. `recipients` is
   `["webhook"]` once the event of the incident's current state was sent, else `[]`. When
   `[alerts]` is declared, each check first sends again the `opened` event of every open
   incident whose `recipients` is `[]`; a `resolved` event that failed is not sent again.
   These rows are written directly in the finalizer's transaction (MG-REQ-1102.3), not
   loaded from the journal, so reloading a journal never changes them.
6. MG-REQ-1124.6: the kinds are decided from the run's own plan and results: a failed step,
   a blocking test, a volume monitor's `warned` result, the run's duration and the
   `ops.runs` history. The root of MG-REQ-1125.1 uses the plan's model graph.

- Kind: behavior
- Decision: 0105
- Verify: test `mg_req_1124_alert_types_sent_by_webhook`

### MG-REQ-1125 · One incident, one alert

Mergus MUST walk lineage up to the first failing point and send one alert with the probable
cause, grouping the alerts of affected tables and repeats into it. The alert carries the
model `owner` and MUST resolve itself when a later run passes.

1. MG-REQ-1125.1: the root of a failed or blocked run is each failing model none of whose
   upstream models failed in that run; its `cause` is the first line of its error message, or
   `test <test> failed` for a blocking test, and its `code` is that error's code. The root of
   the other kinds is the table, the run or the schedule they name, with the code `MG-1105`
   (`freshness_breach`), `MG-1106` (`volume_anomaly`), `MG-1107` (`abnormal_duration`) or
   `MG-1108` (`emergency_brake`). `affected_tables` are the root and every table downstream of
   it that the run did not publish.
2. MG-REQ-1125.2: an incident is open per environment, kind, root and code. A later run that
   finds the same key open changes nothing and sends nothing.
   `incident_id` is drawn from the `Random` port like `run_id` (MG-REQ-0296.1).
3. MG-REQ-1125.3: an open incident is resolved by the first later run of the environment in
   which its root model succeeds, its table is fresh again (or by the scheduler's breach check,
   MG-REQ-0732.1), its monitor passes or its run
   lasts no longer than the limit of MG-REQ-1124.2; an `emergency_brake` incident by
   `mergus schedule resume`. Resolving sends the `resolved` event once.
4. MG-REQ-1125.4: `owner` is the root model's `owner` (MG-REQ-0183), null when undeclared.
   The incident is the `ops.incidents` row of the same id.

- Kind: behavior
- Decision: 0105
- Verify: test `mg_req_1125_alerts_grouped_by_root_cause`

### MG-REQ-1126 · OpenTelemetry

A run MUST be a trace and each stage, model and segment a span, following OpenTelemetry
semantic conventions. Export by OTLP or to local files is optional; when the destination
fails, the run continues and the journal keeps everything.

- Kind: behavior
- Verify: test `mg_req_1126_otel_trace_shape`
- Phase: 0.12

### MG-REQ-1127 · OpenLineage

Mergus MUST emit OpenLineage run events (start, complete, fail) with dataset schemas and
column lineage, to a file or an HTTP endpoint, only when configured.

- Kind: behavior
- Verify: test `mg_req_1127_openlineage_events`
- Phase: 0.12

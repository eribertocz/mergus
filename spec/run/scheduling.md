---
id: run-scheduling
title: Freshness, triggers, the publisher lease and coalescing
crate: mergus-schedule
phase: "0.8"
status: draft
depends_on: [run-stages, run-plan, project-project-toml, observability-insight]
---

# Scheduling

The user declares how fresh data must be, not when to run. A gold table's `fresh` target is
the main trigger; `[[triggers]]` add fixed times and source checks. Every scheduled run is a
`mergus run --env <env>` that a person or an external orchestrator could start, and it
computes only what changed (MG-REQ-0712).

```toml
[schedule]
time_zone = "America/Lima"   # zone of every cron expression; default "UTC"
pause_after = 3              # consecutive failed runs before the schedule pauses; default 3

[[triggers]]
name = "weekday_morning"
cron = "0 6 * * 1-5"         # at 06:00, Monday to Friday

[[triggers]]
name = "new_orders"
source = "orders"            # a source declared in sources/
every = "5 minutes"          # how often it is checked for new data; default "15 minutes"
```

| Key | Type | Default | Meaning |
|---|---|---|---|
| `[schedule] time_zone` | IANA time zone name | `"UTC"` | Zone in which every `cron` is read |
| `[schedule] pause_after` | integer from 1 to 100 | `3` | Consecutive failed runs that pause the schedule (MG-REQ-0737) |
| `[[triggers]] name` | name of MG-REQ-0305 | required | Names the trigger in `why`, `schedule status` and alerts |
| `[[triggers]] cron` | cron expression | — | Starts a run at the times it matches |
| `[[triggers]] source` | name of a declared source | — | Starts a run when the source has new data |
| `[[triggers]] load` | `"all"` or list of connections and loaded tables | — | Only loads them (MG-REQ-0733.8, phase 0.10) |
| `[[triggers]] every` | duration, as the model option `wall_time` (MG-REQ-0384.1) | `"15 minutes"` | How often a `source` trigger is checked; with `source` only |

| Trigger | Declared as | Phase |
|---|---|---|
| Manual or external orchestrator | `mergus run` | 0.2 |
| Freshness | `fresh` of a gold table | 0.8 |
| Fixed times | `[[triggers]]` with `cron` | 0.8 |
| New source data, new files | `[[triggers]]` with `source` | 0.8 |
| Another project published | — | 1.5 |

### MG-REQ-0731 · Freshness drives runs

A gold table with `fresh` MUST be run when its age is about to exceed the target, and MUST
NOT be computed again when its inputs have no new data.

1. MG-REQ-0731.1: the age of a gold table is the time since its inputs were last checked: the
   clock minus the oldest, across the raw tables the gold table reads through its lineage
   (until phase 0.10, seeds, `connect` and `live` tables excluded), of the `started_at` of that raw table's
   newest `ops.loads` row (`contracts/ops-tables.md` §2) with status `succeeded`, made by a
   run of this environment (its `run_id` in the environment's `ops.runs`), whether or not
   that load brought rows. Data that did not change at its source is not old.
2. MG-REQ-0731.2: a gold table is due when its age plus the expected duration reaches
   `fresh`. The expected duration is the median `duration_ms` of the environment's last 10
   `ops.runs` rows of command `run` and status `succeeded`, when there are at least 3;
   otherwise a tenth of `fresh`. A gold table one of whose raw tables has no such row yet is
   due at once.
3. MG-REQ-0731.3: a gold table that reads no raw table has no age: it is never due and never
   in breach, and `fresh` on it is the warning `MG-0718`.
4. MG-REQ-0731.4: the scheduler runs the due tables with the selection `+<model>` of each
   (MG-REQ-1305), so it extracts only their sources. That run skips every model whose inputs
   did not change (MG-REQ-0712).
5. MG-REQ-0731.5: until phase 0.10, when lineage comes from `inputs` and needs no Python, `status`, `validate` and the scheduler read the lineage of a `.py` model
   with the project's Python (MG-REQ-0679). When that Python cannot be started, they report
   the warning `MG-0719`, which names the interpreter tried, judge no gold table whose
   lineage passes through a `.py` model (neither due nor in breach, and no `MG-0718` for it),
   and otherwise go on with exit code 0 (decision 0139). With `--json`, the warning is a
   `diagnostic` event of `validate`; beside the document of `status` (MG-REQ-0261.1), and for
   the scheduler, which prints only the streams of its runs (MG-REQ-0748.5), it is printed for
   a person on standard error.

- Kind: behavior
- Verify: test `mg_req_0731_fresh_runs_only_with_new_data`
- Decision: 0131, 0201

### MG-REQ-0732 · Freshness breach

A gold table older than its `fresh` target MUST raise an incident and be marked in the
manifest's quality state.

1. MG-REQ-0732.1: a gold table is in breach when its age (MG-REQ-0731.1) exceeds `fresh`. The
   scheduler checks every such table at every tick, and every run at its end (MG-REQ-1124.2);
   a breach opens a `freshness_breach` incident with `MG-1105` (MG-REQ-1125.1) whose `run_id`
   is that of the environment's current manifest. An environment that never published has
   no breach, and neither has a gold table with no age: one with a raw table that has no
   such row yet (MG-REQ-0731.2) or that reads no raw table (MG-REQ-0731.3).
2. MG-REQ-0732.2: no manifest is written to mark a breach: a publication carries
   `health.status` `stale` for a table in breach at that moment (MG-REQ-0259.3).
3. MG-REQ-0732.3: one incident stays open per table while the breach lasts (MG-REQ-1125.2);
   it is resolved by the first check that finds the table out of breach (MG-REQ-1125.3).

- Kind: behavior
- Verify: test `mg_req_0732_freshness_breach_recorded`
- Decision: 0131

### MG-REQ-0733 · Triggers

Triggers MUST be declared in `project.toml` `[[triggers]]`, in standard cron and TOML syntax,
and every `source` trigger MUST respect its `every` as a minimum pause.

1. MG-REQ-0733.1: a trigger has `name` and exactly one of `cron` and `source`; `every` only
   with `source`, from 1 minute, a duration as the model option `wall_time` takes it
   (MG-REQ-0366.5). Names are unique. `time_zone` is a name of the IANA time zone
   database that the binary embeds, so two machines read a time alike.
2. MG-REQ-0733.2: `cron` has the five fields of POSIX `crontab`, minute (0–59), hour (0–23),
   day of month (1–31), month (1–12) and day of week (0–6, 0 Sunday), plus the step and the
   Sunday `7` of cron(5). Fields are separated by one space. A field is `*`, `*/n`, or a
   comma list of items; an item is a number, `a-b` or `a-b/n`, with `a` not above `b` and `n`
   from 1. As in cron(5), when both day fields start with a character other than `*`, a day
   matching either one matches; otherwise a day must match both. No names, seconds or `@`
   forms.
3. MG-REQ-0733.3: a `cron` trigger fires once at each minute it matches, read as wall-clock
   time in `time_zone`. A local minute skipped by a daylight-saving change does not fire; a
   repeated one fires at its first occurrence.
4. MG-REQ-0733.4: a `source` trigger checks its source every `every`, with the session, the
   protections and the timeouts of an extraction (MG-REQ-0429), and fires when:
   - for a files source (`extract/files.md`), the listing holds a file that MG-REQ-0453.1
     would not call unchanged and whose path, size and modification time the trigger's
     previous firing listing did not hold;
   - for another source, the largest value of the `incremental` column of any of its tables,
     asked of the source, is greater than that table's last `watermark_after` in the load
     registry (MG-REQ-0514, from phase 0.10 MG-REQ-0542);
   - for any source, that registry has no load of it with `result = 'ok'`.
   A check that fails fires nothing, prints one line and is tried again after `every`. A
   source of kind `rest`, a non-file source with no `incremental` table and, until phase 0.10, one in `connect` or
   `live` or with `raw = false` cannot be a trigger.
5. MG-REQ-0733.5: a fired `cron` trigger runs the environment with no selection; a fired
   `source` trigger runs the selection `source:<s>+` (MG-REQ-1305), `<s>` its `source`.
6. MG-REQ-0733.6: an entry against .1 to .4, or a `[schedule]` value out of its range, is the
   error `MG-0712`, exit code 1, naming the file, the line, the key and what to change, raised
   by `validate` and every command that reads `project.toml`.
7. MG-REQ-0733.7: in the project schema, every key of `[schedule]` and `[[triggers]]` carries
   `description`, `default` and `examples` as MG-REQ-0385 will require of every key.

8. MG-REQ-0733.8: from phase 0.10 a trigger may have `load`, `"all"` or a non-empty list of connections and loaded tables: it loads them and computes no model (MG-REQ-0756.2). A list that is wrong is an error as in .6.

- Kind: behavior
- Verify: test `mg_req_0733_triggers_validated_and_fired`
- Decision: 0131, 0201

### MG-REQ-0734 · One publisher at a time

Only one run MUST publish to an environment at a time, through a lease with expiry and
heartbeat. An expired lease of a dead run MAY be taken by another run. The lease avoids wasted
work; the pointer's compare-and-swap (MG-REQ-0248) stays the guarantee.

1. MG-REQ-0734.1: the lease is the document `envs/<environment>/.lease` beside the pointer
   (MG-REQ-0246.1): the canonical JSON of {`run_id`, `command`, `host`, `project`, `pid`,
   `acquired_at`, `expires_at`}, `project` the absolute project root and `expires_at` two
   minutes after its write. Every command that moves a pointer (`run`, `backfill`, `promote`,
   `rollback`, and later `restore-table`) takes the lease of the environment whose pointer it
   moves, before it extracts or changes anything, and after it holds its run lock of
   MG-REQ-0503.3, which `promote` and `rollback` take too. A project with no gold model
   (MG-REQ-0719.5) takes none.
2. MG-REQ-0734.2: on a local disk every read and write of the lease holds the operating-system
   lock of MG-REQ-0248.2, and the version of a lease is its bytes; it is taken by creating it
   only when absent. On an object store, from the phase that publishes there (MG-REQ-0719.6),
   the version is the store's entity tag and writes use its if-absent and if-match conditions.
3. MG-REQ-0734.3: the holder renews it every 30 seconds and once more immediately before it
   moves the pointer, each time by a write conditional on the version it wrote last. The
   lease is lost when a renewal is refused, or when none succeeded for 90 seconds.
4. MG-REQ-0734.4: clocks of two machines are never compared alone. A lease is dead when its
   `host` is this machine, its `project` this project root, and the run lock of its `run_id`
   (MG-REQ-0503.3) exists and can be taken; or when a command about to take the lease finds
   its `expires_at` past by its own clock, waits 90 seconds, reads it again and finds the
   same version. A dead lease is replaced by a write conditional on the version read.
   Readers that do not take the lease (a tick, `schedule status`, `why`) count it live unless
   the first test proves it dead or its `expires_at` is more than 90 seconds past by their
   clock; a run then started applies the whole test before it takes the lease.
5. MG-REQ-0734.5: a command that finds a live lease stops before any change with `MG-0713`,
   exit code 4, retryable (MG-REQ-0147), naming the `run_id`, `command`, `host` and
   `expires_at` of the lease.
6. MG-REQ-0734.6: a run that lost its lease stops before moving the pointer with `MG-0714`,
   exit code 4, retryable; nothing is published.
7. MG-REQ-0734.7: the finalizer removes the lease only while it still holds the version its
   command wrote last.

- Kind: behavior
- Verify: test `mg_req_0734_single_publisher_lease`
- Decision: 0131

### MG-REQ-0735 · Triggers during a run coalesce

Triggers received during a run MUST be merged into at most one pending run, which processes
everything new.

1. MG-REQ-0735.1: a trigger that fires, or a gold table that becomes due, while a run of the
   environment is in progress, while its lease is live (MG-REQ-0734.4), or while the schedule
   is paused, adds
   its reason and its selection to the one pending run of the schedule state (MG-REQ-0749); a
   second pending run is never recorded.
2. MG-REQ-0735.2: at the first tick with no run in progress, no live lease and no pause, the
   scheduler starts the pending run once, with the union of its selections, or with no
   selection when one of its reasons had none. A retry planned at that tick (MG-REQ-0736)
   takes the pending reasons and selections instead: one run starts, never two.

- Kind: behavior
- Verify: test `mg_req_0735_triggers_coalesce`
- Decision: 0131

### MG-REQ-0752 · A dead run is seen before it is cleaned

A command that takes the lease MUST apply the first test of MG-REQ-0734.4 before anything deletes the lock
file of a dead run (MG-REQ-0503.1), so that on the same machine the next run starts at once after a
crash, with no wait and no `MG-0713`. The missing lock file of a run whose lease names this
machine and this project also proves it dead.

- Kind: behavior
- Phase: 0.13
- Verify: test `mg_req_0752_next_run_starts_at_once_after_a_crash`
- Depends: MG-REQ-0734, MG-REQ-0503
- Decision: 0173

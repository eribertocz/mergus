# The texts of `mergus-schedule`: why the scheduler cannot go on (MG-REQ-1318).

schedule-running = a scheduler of `{ $environment }` already runs on `{ $host }` with process id { $pid }
schedule-state = the schedule state cannot be used: { $detail }
schedule-start = the run could not be started: { $detail }
schedule-no-freshness = the freshness of the gold tables cannot be read: { $message }
schedule-no-tables = the gold tables cannot be read: { $message }
schedule-incident-later = the incident of the emergency brake is recorded at the next tick: { $message }
schedule-breaches-later = the breaches are checked again at the next tick: { $message }
schedule-no-project = the project cannot be read: { $message }
schedule-started = run started (the whole environment): { $reasons }
schedule-started-selection = run started ({ $selection }): { $reasons }
schedule-loading = loads started (every table): { $reasons }
schedule-loading-some = loads started ({ $selection }): { $reasons }
schedule-ended = run ended with exit code { $code }
schedule-ended-by-signal = run ended with exit code none: a signal ended it
schedule-retry-planned = retry planned at { $at } with { $left } retries left after it
schedule-braked = paused by the emergency brake after { $count } consecutive runs whose models failed; raw goes on loading; run `mergus schedule resume` once their cause is fixed
schedule-paused = paused by `mergus schedule pause`
schedule-is = the schedule is { $reason }
schedule-not-changed = its state was not changed
schedule-broken = the state of the schedule of `{ $environment }` could not be read; it is kept as that of `{ $environment }.broken` and the schedule starts from an empty state
schedule-due = `{ $model }` is due: fresh `{ $fresh }`
schedule-fired = trigger `{ $trigger }` fired at its time
schedule-found = trigger `{ $trigger }` found new data in source `{ $source }`
schedule-check-failed = trigger `{ $trigger }`: the check of source `{ $source }` failed: { $message }; it is tried again in { $every }
schedule-unknown-host = an unknown host
schedule-unknown-pid = unknown

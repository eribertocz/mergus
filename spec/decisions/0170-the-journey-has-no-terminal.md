# 0170 · The journey of a person has no terminal in it

- Status: accepted
- Date: 2026-12-24
- Amends: 0144
- Rules: MG-REQ-1430, MG-REQ-1461, MG-REQ-1462, MG-REQ-1463

## Context
Written from the first minute to the last, the journey of 0.10 broke in three places for a person
without a terminal: a project was created with a command, the hour of the runs was a line of a
file, and a published table could not be taken to Excel. The owner asked on 2026-12-24 that these
parts are solved as well as the large tools of this kind solve them.

What those tools do, read on 2026-12-24:
- Fivetran tests a connection when it is saved and again on demand, lets the person choose tables
  and columns, and offers intervals up to a daily run with its hour.
- Airbyte offers three kinds of schedule: manual, every some hours, and cron with a time zone.
- Metabase cuts an Excel download at the row limit of Excel; the Databricks SQL editor limits a
  download by size. Both are ways to lose rows without seeing it.

## Decision
Creating or opening a project, the schedule with its alert, and the download enter 0.10. Three
points go further than those tools: the next three runs are shown before saving, so that a time zone
is not guessed; a run missed because the computer was off is said and not hidden; and a file is
never cut in silence. Mergus runs on the person's own computer, so the page says that nothing runs
while it is off, instead of promising what only a server gives.

## Consequences
MG-REQ-1461 joins #861, MG-REQ-1462 joins #860 and MG-REQ-1463 joins #859. A schedule that starts with the
computer by itself, and alerts by email, are left for a later version. The writer of `.xlsx` is a new
dependency under MG-REQ-0185.

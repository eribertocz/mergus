# 0142 · Two versions review the whole product before 1.0

- Status: accepted
- Date: 2026-12-22
- Context for: roadmap phases 0.13, 0.14 and 1.0, MG-REQ-1790.

## Context
Every version up to 0.12 adds its own areas, and each pull request is reviewed against its own
rules. No version looked at the product as a whole. On 2026-12-22 the owner asked for one before
1.0, by areas, that takes Mergus to the highest level: lineage first, then quality, security,
scalability, maintainability, a premium UI, premium data lineage, an unbreakable data store and
speed, with room for good new features. The owner approved two versions and the new date of 1.0,
and said that both are tentative: more areas and features may join.

## Decision
- Two versions stand between 0.12 and 1.0, because the work does not fit one version of five
  days (MG-REQ-1790) and the second builds on the first:

| Version | Areas |
|---|---|
| 0.13 Solid base | Lineage: exact and complete down to the column. Data quality. The data store: power cuts, corruption, full disks and recovery. Security: attacks tried against the threat model. Maintainability of the code |
| 0.14 Premium | The UI and the visual lineage. Speed and scale, measured with large data. Error messages and documentation. The whole product tried as a new user |

- Each area has four steps: an audit of what exists, with its findings written down; a
  measurable goal, set as a rule from that audit; the corrections; and the new features that the
  audit shows are worth it.
- The audits only read, so they MAY start before 0.13, when that takes no session or CI run
  from the current version. A finding that makes a released version unsafe does not wait: it is
  handled as a defect at once.
- New features found this way are proposed to the owner, who chooses. Moving one in or out is a
  change of scope.
- 1.0 adds a gate: every area meets its goal, and no finding of an audit that blocks is open.
- Target dates, tentative: 0.13 on 2027-01-15, 0.14 on 2027-01-20 and 1.0 on 2027-01-25. It was
  2027-01-15 for 1.0. When the scope grows, a version is added or the dates move; the scope is
  not cut to keep a date (decision 0140).

## Consequences
- The rules of 0.13 and 0.14 do not exist yet. They are written from the audits, at the latest
  in the hand-over of 0.12 and of 0.13 (MG-REQ-1755).
- 1.0 still adds no rule of its own.
- The targets of `cli/performance.md` stay due in 0.11; 0.14 measures them again with larger
  data and may raise them.

# 0198 · No compatibility until 1.0

- Status: accepted
- Date: 2026-12-27
- Amends: 0101, 0119, 0138, 0197
- Rules: MG-REQ-0206, MG-REQ-0366, MG-REQ-0384, MG-REQ-0388, MG-REQ-0389, MG-REQ-0531, MG-REQ-0537, MG-REQ-0658, MG-REQ-0676, MG-REQ-0806, MG-REQ-1008, MG-REQ-1541, MG-REQ-1542, MG-REQ-1543, MG-REQ-1544, MG-REQ-1546, MG-REQ-1547, MG-REQ-1548, MG-REQ-1552, MG-REQ-1553, MG-REQ-1554, MG-REQ-1558, MG-REQ-1629, MG-REQ-1796, MG-REQ-1798

## Context
A form that was replaced had to work until 1.0, state was migrated from each version to the next, and older versions of the contracts were read.
The names of 0.11 (decision 0196) cannot live beside those of 0.10, and each version carried more code for the former ones.

## Decision
The owner decided on 2026-12-27: until 1.0, and in 1.0 itself, there is no compatibility with a former version, without exception: not of what a
person writes, nor of the data, nor of the contracts. What is replaced is removed, with all the code that reads or converts it.
Compatibility starts after 1.0, with what 1.0 wrote. The rules of upgrading without computing again (MG-REQ-1542 to MG-REQ-1544) wait for it.

## Alternatives
- Both forms until 1.0: two rules for the same thing, and more code and tests in each version.
- A command that converts a project, or that migrates its data alone: the former code would go on living inside it. The owner refused both.

## Consequences
Decision 0200 keeps the tables of the store out of this one: they are of the company.
When a version changes the state version, the data are loaded again, and what the source no longer has is lost for the new version: the owner was
told so. Mergus deletes nothing: the version that wrote the data still opens them. Files are corrected by hand with the errors and the release notes.
Contracts that other projects read change together with them. `mergus migrate` goes, and the release sheet for Ornis says `none`.

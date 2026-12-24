# 0167 · Sessions write, subagents only read

- Status: accepted
- Date: 2026-12-24
- Context for: MG-REQ-1717, MG-REQ-1702, MG-REQ-1714

## Context
MG-REQ-1702 and MG-REQ-1714 already give each issue one new session, one pull request and files
no parallel issue changes. No rule said what a subagent may do, and the lessons said not to use
one for reviews. A long session reads all its memory again at each step, which costs tokens.

## Decision
The owner decided on 2026-12-24: work that writes code goes to a separate session, closed when
its work ends. A subagent does only a short task that reads, at most two at once.

## Consequences
The rule applies to work that starts after it; sessions under way go on. Reviews, tests and
approvals do not change.

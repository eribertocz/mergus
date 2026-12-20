# 0065 · Data tokens follow writes, not row comparison

- Status: accepted
- Date: 2026-12-03
- Context for: phase 0.5 (`architecture/invariants.md` MG-REQ-0142, `model/refresh.md`
  MG-REQ-0655, `contracts/menura-catalog.md` MG-REQ-0213), #384, #426

## Context
INV-03 (MG-REQ-0142) said a period whose data did not change keeps its token, but did not say
how a run decides "did not change". MG-REQ-0655.3 sent the question to INV-03.
MG-REQ-0251 already let a rewrite with identical rows change the table's token. Stage 6 gives
every table or period the run wrote a new token, and no crate compares rows.

## Decision
A run decides "changed" by what it writes (MG-REQ-0142.1). A table or period the run did not
write keeps its token. One it wrote gets a new token, even when its rows are identical. Equal
tokens always mean equal data, which is what consumers and Menura (CAT-7.1.1) rely on. A new
token does not prove a change. A lookback period is a written period (MG-REQ-0655).

## Consequences
- No extra read of previous data, and no content hash to specify or store.
- Lookback creates new tokens for the periods it recomputes. A consumer cache keyed on period
  tokens is rebuilt for those periods only. This is correct, just less efficient.
- Rejected for now: comparing rows with the previous version (a read per written table or
  period), and a content hash computed while writing (a new hash rule and storage). Either can
  later narrow MG-REQ-0142.1 by a specification change without breaking any consumer, because
  equal tokens still mean equal data.
- The test name `mg_req_0655_lookback_recomputes_without_token_noise` is kept so the existing
  test still traces. Its tokens are covered by MG-REQ-0142.

## Amendment (2026-12-20, #797)

A write that changes no row (an append of no row, or a replace by no row of a table or period
that holds none) is not a write for MG-REQ-0142.1: the table or period keeps its token. On
the real DuckLake adapter a transaction that changes nothing makes no snapshot, so the run has
no version of its own for that table; the data are equal, so the kept token still means equal
data. This narrows MG-REQ-0142.1 as the consequences above allow. Rejected: a commit-log row
written to force a snapshot (a table of the adapter's own, only to change a token), and a stage
6 refusal of a commit without a new version (behavior no rule defines).

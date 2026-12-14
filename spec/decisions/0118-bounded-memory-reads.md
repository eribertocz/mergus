# 0118 · Reads stream and loads filter in SQL; the scale target is 1M entities x 60 months

- Status: accepted
- Date: 2026-12-14
- Context for: `contracts/adapter.md` MG-REQ-0279, `extract/loads.md` MG-REQ-0460,
  `cli/performance.md` MG-REQ-1353, #682, audit finding AUD-04 (decision 0112)

## Context
The DuckLake adapter's `read_at` collected a whole version into a `Vec` before returning a
`BatchStream` (`mergus-adapter-ducklake/src/adapter.rs:287-306`), and chunked loads
concatenated the whole change history and filtered it in Rust (`mergus-runtime/src/chunk_rows.rs:49-55`).
Memory grew with the table and each load re-read every earlier load. The largest data test had
100,000 rows; the owner's scale question was one million entities with 60 monthly partitions.

## Decision
- Phase 0.9: streaming reads in the adapter contract, with a peak-memory check in the
  conformance kit; loads select rows by SQL predicates, with a test that fails when work grows
  with history.
- Phase 0.11: the scale target, 60 million rows and then ten times more, under the memory
  limit, with a regression budget of 10 %.

## Consequences
- Implementation issues in `mergus-adapter-ducklake`, `mergus-certify` and `mergus-runtime`
  (or `mergus-load` after decision 0111) follow in phase 0.9.
- The reference server and its benchmark harness are defined by #680.

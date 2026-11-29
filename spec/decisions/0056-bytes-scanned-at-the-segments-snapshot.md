# 0056 · Bytes scanned are measured at the snapshot the segments read

- Status: accepted
- Context for: phase 0.4 (`run/stages.md`, MG-REQ-0718.2)

## Context
MG-REQ-0718.2 checked bytes scanned "before stage 5 starts". But a run that extracts writes
raw inside stage 5, and the one raw snapshot the segments read is taken after the extractions
(MG-REQ-0704). A check before stage 5 measures files the segments never read, and misses the
ones the extractions add (#332).

## Decision
1. Bytes scanned are measured at the raw snapshot the segments read, once, after the
   extractions and before the first segment. A limit stop there writes no model output.
2. Data files and delete files both count, because a reader reads both.
3. A table with no files at that snapshot counts 0, and so does a `raw = false` source,
   which is not on DuckLake.

Rejected: measuring at raw's latest snapshot before the extractions. It is simpler, but it
measures the wrong files on every run that extracts.

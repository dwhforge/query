# Plan: compact `query_edit` wire (optional)

**Status:** Deferred — measurements argue against a blind redesign.  
**Evidence:** [`../technical/query-edit-ipc-perf.md`](../technical/query-edit-ipc-perf.md)

## Decision to date

Retain full-Project request/response for correctness and dependency evidence at typical project sizes (≤~1k Queries).

## When to reopen

Product telemetry shows frequent edits on graphs approaching multi-thousand Queries **and** wire/serde dominates user-visible latency.

## Then

1. Write an ADR comparing full Project vs patch response vs op-specific request vs revision-bound context.
2. Preserve Rust validation and complete dependency evidence.
3. No persistent Host editing sessions without evidence they are necessary.

# Plan: Host concurrency OpenSpec / ADR follow-up

**Status:** Open  
**Current reference:** [`../technical/host-concurrency-model-tokio.md`](../technical/host-concurrency-model-tokio.md)

## Still owed

1. OpenSpec change (and ADR if the lifecycle contract changes) for multi-connection + busy/Conflict admission as a **product** contract — not only the technical note.
2. Confirm client classification of interrupt/cancel replies across Desktop IPC and CLI `HostProcess` (structured `error_detail` vs string-only paths).
3. Optional: eliminate Desktop `host-runtime.mjs` bundle indirection ([`application-sdk-electron-adapter-note.md`](application-sdk-electron-adapter-note.md)).

Process-local `ResourceGate` + Unix flock are already implemented; do not re-document them here.

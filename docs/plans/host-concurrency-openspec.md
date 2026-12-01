# Plan: Host concurrency OpenSpec / ADR follow-up

**Status:** Open  
**Current reference:** [`../technical/host-concurrency-model-tokio.md`](../technical/host-concurrency-model-tokio.md)

## Still owed

1. OpenSpec change (and ADR if the lifecycle contract changes) for multi-connection + busy/Conflict admission as a product contract — not only an implementation note.
2. Confirm client classification of interrupt replies without `error_detail` (see technical note §10).
3. Optional: Electron main → shared `HostProcess` framing ([`application-sdk-electron-adapter-note.md`](application-sdk-electron-adapter-note.md)).

Process-local `ResourceGate` + Unix flock are already implemented; do not re-document them here.

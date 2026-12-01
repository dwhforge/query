# Technical documentation

Implementation-facing docs for DWHQuery: architecture, developer setup, IR, Host/RPC, useful audits and benchmarks.

| Doc | Role |
|-----|------|
| [DESIGN.md](DESIGN.md) | Product / UX north star |
| [SPEC.md](SPEC.md) | Product IR overview (≠ OpenSpec capability specs) |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Current runtime layout, Host, packages, RPC |
| [host-concurrency-model-tokio.md](host-concurrency-model-tokio.md) | Current Host concurrency & resource ownership |
| [GETTING_STARTED.md](GETTING_STARTED.md) | Install, first launch, troubleshooting |
| [export-and-run.md](export-and-run.md) | Export / dbt / destination |
| [DEMOS.md](DEMOS.md) | Labs and fixtures |
| [host-concurrency-model-tokio.md](host-concurrency-model-tokio.md) | Host concurrency & resource ownership |
| [query-edit-ipc-perf.md](query-edit-ipc-perf.md) | Measured `query_edit` IPC cost |
| [zero-manual-domain-mapping-exceptions.md](zero-manual-domain-mapping-exceptions.md) | Living exception register |
| [assets/](assets/) | Screenshots referenced by README / optional capture |

Policy: [`../documentation-policy.md`](../documentation-policy.md).

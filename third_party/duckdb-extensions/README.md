# DuckDB extensions (staging)

Versioned downloads land here; the **ship folder** used at runtime is flat:

- `extensions/` — next to `dwh-host` / Electron portable / repo root  

```bash
./infra/scripts/fetch-duckdb-extensions.sh v1.4.0
```

See [ADR-0011](../../docs/adr/0011-offline-duckdb-extensions.md).

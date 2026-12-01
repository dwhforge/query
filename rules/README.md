# Repository rules

`rules/` is the **tool-independent** control plane for how changes are classified and verified.

It does **not** redefine product behavior. Product “what” lives in ADRs and OpenSpec.

```text
docs/adr/**           WHY — accepted architectural decisions
openspec/specs/**     WHAT — merged behavioral contracts
openspec/changes/**   WHAT WE ARE CHANGING — proposal → specs → design → tasks
rules/**              HOW — change classes, workflows, verification invocations
docs/technical|plans|methodology/**  guides, open work, theory
AGENTS.md             short router for coding agents (points here)
.cursor/rules/**      Cursor adapter only — must not fork policy
```

## How to use

1. Classify the change (`rules/policy.yaml` → `change_classes`).
2. Load only the workflows that policy selects (`rules/workflows/*`).
3. Run the **registered** verification commands for that class — do not invent substitutes.
4. If required evidence is unavailable, stop with `MISSING_EVIDENCE` rather than weakening checks.
5. If scope expands into domain/persistence/runtime, escalate to the stricter class.

## Authority order

1. Accepted ADRs under `docs/adr/` for durable architecture.
2. Merged `openspec/specs/<capability>/spec.md` for current behavior.
3. In-flight `openspec/changes/<id>/` until merged.
4. `rules/policy.yaml` for verification obligations.
5. `AGENTS.md` for agent orientation (must not contradict 1–4).

Cursor `.mdc` files may **point** at these rules; they must not silently soften them.

## Finding verification

- Lightweight docs: `node frontend/scripts/test-ux-docs.mjs` (see `workflows/verification.md`).
- Contracts: `workflows/contracts.md` → `npm run types:generate` / `types:check`.
- Full product gates: listed under `verification` in `policy.yaml` and `workflows/verification.md`.

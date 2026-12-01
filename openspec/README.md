# OpenSpec

Accepted record-centric Matching redesign: [ADR-0052](../docs/adr/0052-matching-relationship-workbench.md)
and [Unified Matching relationship workbench](changes/unified-matching-workbench/proposal.md).
**Bounded runtime contracts implemented, verified and merged.**
One record-first review, one multi-provenance related-LEFT list, explicit source-scoped
confirmation and bounded actual JOIN inspection build on ADR-0051. See the
[runtime evidence](changes/unified-matching-workbench/runtime-report.md). Unsupported
arbitrary-large reverse enumeration and predecessor residual risks remain separate.
Merged [Matching](specs/matching-workspace/spec.md),
[JOIN diagnostics](specs/join-diagnostics/spec.md), and [Help Lab](specs/help-lab/spec.md)
contracts cover only delivered behavior; independent usability/performance acceptance
remains tracked, not silently closed.

Unified Matching Workspace: [ADR-0051](../docs/adr/0051-unified-matching-workspace.md).
Basic real-data Fuzzy/LLM, Advanced live plan execution and read-only Lens
Candidates are implemented; delivered contracts are merged into
[Matching](specs/matching-workspace/spec.md),
[batch](specs/unified-batch-tuple-matching/spec.md) and
[No match](specs/join-lens-no-match/spec.md).
The [implementation report](changes/unified-matching-workspace/report.md) records
actual verification and revisions. The [change](changes/unified-matching-workspace/tasks.md)
remains **open for product acceptance/P2 risks**. Bounded beyond-shortlist verified
lookup and the requested critical App/Electron interleavings are now delivered;
[P1 evidence](changes/unified-matching-workspace/p1-residual-report.md) records
actual results. Dictionary-scale performance, confidence-bulk coverage and the
historical preview-flake cause remain unresolved.

Current batch decision: [ADR-0050](../docs/adr/0050-unified-batch-tuple-matching.md).
~~[unified-batch-tuple-matching](changes/unified-batch-tuple-matching/)~~ —
**implemented; contract merged** → [merged batch spec](specs/unified-batch-tuple-matching/spec.md).
Find Matches supersedes the primary scalar/composite Auto UI and Quick match copy;
explicit full-tuple decisions, atomic Mapping + Apply, local definition freshness.
[Evidence report](changes/unified-batch-tuple-matching/report.md) records verified
handoff results, the parallel native SIGSEGV, and unverified integrations. Parent
review/final validation pending; Suggest Right remains unchanged; ADR-0051 now hosts contextual Matching and batch review together.

Spec-driven changes for DWHForge Query. Product decisions remain in `docs/` (DESIGN, ADR). OpenSpec tracks **behavior deltas** for a change before/while implementing.

**Agents:** required workflow is in [`AGENTS.md`](../AGENTS.md) and [`.cursor/rules/adr-openspec.mdc`](../.cursor/rules/adr-openspec.mdc) (`alwaysApply`).

```text
openspec/
  changes/<id>/
    proposal.md    # why / scope
    design.md      # how (optional for small changes)
    specs/...      # DELTA: ADDED/MODIFIED requirements + scenarios
    tasks.md       # implementation checklist
  specs/           # ARCHIVED SoT: merged capability specs after apply/archive
```

- **While building:** edit `changes/<id>/specs/<capability>/spec.md`.
- **When the change is finished:** merge those deltas into `specs/<capability>/spec.md` (create the tree if missing). **Completed changes must merge here** — not left only under `changes/`.
- Do not confuse with [`docs/technical/SPEC.md`](../docs/technical/SPEC.md) (product IR overview).

Active changes:

- [Rust domain authority](changes/rust-domain-authority/proposal.md) —
  [ADR-0056](../docs/adr/0056-rust-domain-authority.md) (**Accepted**).
  Authoritative domain semantics in Rust; Application orchestrates; UI presents.
  **Zero manual domain mapping** (ts-rs → direct TS consumption). Phase 1
  suspended pending [model-boundary audit](../docs/technical/zero-manual-domain-mapping-audit.md).
  No repo restructure / no wholesale TS rewrite.

- [Application SDK and Hosts](changes/application-sdk/proposal.md) —
  [ADR-0055](../docs/adr/0055-application-sdk-and-hosts.md). Extract
  `@dwhforge/application`, contracts, node-adapter, UI; Desktop/CLI hosts;
  root npm workspaces; architecture CI. MCP/browser not implemented.
  Domain ownership follow-on: ADR-0056 / `changes/rust-domain-authority/`.


- [Join Lens No match focus](changes/join-lens-no-match-focus/proposal.md) —
  completed; persistent left context, right-pane Suggest, unmatched-only center,
  All rows label, and responsive mapping picker. Contract merged into
  [Join Lens No match](specs/join-lens-no-match/spec.md).

- [Query editing integrity](changes/query-editing-integrity/proposal.md) —
  review follow-up: transparent Join/Append deletion confirmation, graph-snapshot
  revalidation and regression coverage; contracts merged into
  [Query graph editing](specs/query-graph-editing/spec.md) and
  [Query editing boundary](specs/query-editing-boundary/spec.md), under ADR-0048.

- [Query operation boundary](changes/query-editing-boundary/proposal.md) — updated
  roadmap PR-02 complete; [merged contract](specs/query-editing-boundary/spec.md),
  [ownership, standalone use and verification](changes/query-editing-boundary/report.md).

- [Pure Query graph edits](changes/query-graph-editing/proposal.md) — updated
  roadmap PR-01 complete; [merged contract](specs/query-graph-editing/spec.md),
  [ownership and verification](changes/query-graph-editing/report.md).

- [Query workspace / local Inspector editors](changes/query-workspace-inspector/proposal.md) — PR-05 complete; combined-suite reliability gap recorded;
  [merged contract](specs/query-workspace/spec.md),
  [responsibilities, validation and PR-06 tooling handoff](changes/query-workspace-inspector/report.md).

- [Join diagnostics / prepare controller](changes/join-diagnostics-controller/proposal.md) — PR-04B complete;
  [merged contract](specs/join-diagnostics/spec.md),
  [delivery evidence and PR-05 handoff](changes/join-diagnostics-controller/report.md).

- [Query preview controller](changes/query-preview-controller/proposal.md) — PR-04A;
  [merged contract](specs/query-preview/spec.md),
  [delivery evidence and PR-04B handoff](changes/query-preview-controller/report.md).

- [Query context and semantic navigation](changes/query-context-navigation/proposal.md) — PR-03 complete;
  [merged contract](specs/query-navigation/spec.md),
  [delivery evidence and PR-04 handoff](changes/query-context-navigation/report.md).

- [Query project lifecycle controller](changes/project-lifecycle-controller/proposal.md) — PR-02 complete;
  [merged contract](specs/project-lifecycle/spec.md),
  [delivery evidence and PR-03 notes](changes/project-lifecycle-controller/report.md).

- [Typed workspace tabs](changes/typed-workspace-tabs/proposal.md) — PR-01 complete;
  [merged contract](specs/workspace-tabs/spec.md),
  [delivery evidence and PR-02 notes](changes/typed-workspace-tabs/report.md).

- [Matching demo/live separation](changes/matching-demo-live/proposal.md) — PR-00B;
  explicit non-writing offline demo and truthful live-unavailable behavior;
  requirements merged into [Matching workspace](specs/matching-workspace/spec.md)
  under [ADR-0047](../docs/adr/0047-matching-demo-live-boundary.md);
  [delivery evidence and limits](changes/matching-demo-live/report.md).

- [Matching Save acknowledgement](changes/matching-save-ack/proposal.md) — PR-00A;
  explicit persistence outcomes and retryable drafts, with requirements merged
  into [Matching workspace](specs/matching-workspace/spec.md);
  [delivery evidence and limits](changes/matching-save-ack/report.md).

- [Execution confidence](changes/execution-confidence/proposal.md) — PR-04 reproduced preview-state fixes; merged into [execution lifecycle](specs/execution-lifecycle/spec.md); [audit/evidence](changes/execution-confidence/report.md).

- [Flagship comparison navigation](changes/recon-lab-comparison/proposal.md) — PR-03 implemented; [Help Lab SoT](specs/help-lab/spec.md), [evidence](changes/recon-lab-comparison/report.md); prepared example ≠ user success.

- [Flagship micro-hints](changes/recon-lab-hints/proposal.md) — PR-02H implemented; merged into [Help Lab](specs/help-lab/spec.md); [evidence](changes/recon-lab-hints/report.md). Opt-in, two semantic goals, no timer/framework.

- [Flagship task card](changes/recon-lab-task/proposal.md) — PR-02 implemented; merged into [Help Lab](specs/help-lab/spec.md), [ADR-0046](../docs/adr/0046-flagship-lab-assistance.md); see [evidence](changes/recon-lab-task/report.md).

- [Safe Help Lab switch](changes/safe-help-lab-switch/proposal.md) — **implemented; contract merged** → [Help Lab](specs/help-lab/spec.md) ([ADR-0045](../docs/adr/0045-safe-help-lab-switch.md)). Save / Discard / Cancel and independent lab save identity; see [delivery report](changes/safe-help-lab-switch/report.md) for actual tests and broader-suite failures.

- [`changes/matching-workspace/`](changes/matching-workspace/) — Matching tab (ADR-0044); **contract merged** → [`specs/matching-workspace/`](specs/matching-workspace/); see `changes/matching-workspace/report.md` for tested scope / Electron E2E gap

- ~~[`changes/project-relative-load-paths/`](changes/project-relative-load-paths/)~~ — **merged** → [`specs/project-relative-load-paths/`](specs/project-relative-load-paths/) ([ADR-0043](../docs/adr/0043-project-relative-load-paths.md))

- ~~[`changes/join-lens-in-place-confirm/`](changes/join-lens-in-place-confirm/)~~ — **merged** → [`specs/join-lens-in-place-confirm/`](specs/join-lens-in-place-confirm/) ([ADR-0042](../docs/adr/0042-join-lens-in-place-confirm.md))
- ~~[`changes/heavy-preview-sample/`](changes/heavy-preview-sample/)~~ — **merged** → [`specs/heavy-preview-sample/`](specs/heavy-preview-sample/) ([ADR-0041](../docs/adr/0041-heavy-preview-sample.md))
- ~~[`changes/postgres-schema-import/`](changes/postgres-schema-import/)~~ — **merged** → [`specs/postgres-schema-import/`](specs/postgres-schema-import/) ([ADR-0040](../docs/adr/0040-postgres-schema-import.md))
- ~~[`changes/help-lab-catalog/`](changes/help-lab-catalog/)~~ — **merged** → [`specs/help-lab/`](specs/help-lab/) ([ADR-0039](../docs/adr/0039-help-lab-catalog.md))
- ~~[`changes/keymap-apply-operation/`](changes/keymap-apply-operation/)~~ — **merged** → [`specs/keymap-apply-*`](specs/) ([ADR-0038](../docs/adr/0038-keymap-apply-operation.md))
- ~~[`changes/keymap-multi-output/`](changes/keymap-multi-output/)~~ — **merged** → [`specs/keymap-multi-output-*`](specs/) ([ADR-0037](../docs/adr/0037-keymap-multi-output.md))
- [`changes/query-based-mapping-create/`](changes/query-based-mapping-create/) — query-based KeyMap create v0.3.1 ([ADR-0034](../docs/adr/0034-keymap-authoring-context.md))
- ~~[`changes/query-backed-keymap/`](changes/query-backed-keymap/)~~ — **merged** → [`specs/query-backed-keymap/`](specs/query-backed-keymap/) ([ADR-0036](../docs/adr/0036-query-backed-keymap.md))
- ~~[`changes/typed-wire-contract/`](changes/typed-wire-contract/)~~ — **merged** → [`specs/typed-wire-contract/`](specs/typed-wire-contract/) ([ADR-0029](../docs/adr/0029-typed-wire-contract.md))
- ~~[`changes/ui-host-decomposition/`](changes/ui-host-decomposition/)~~ — **merged** → [`specs/ui-host-decomposition/`](specs/ui-host-decomposition/) ([ADR-0032](../docs/adr/0032-ui-host-decomposition.md))
- ~~[`changes/mapping-data-plane/`](changes/mapping-data-plane/)~~ — **merged** → [`specs/mapping-data-plane/`](specs/mapping-data-plane/) ([ADR-0033](../docs/adr/0033-mapping-data-plane.md))
- ~~[`changes/project-format-version/`](changes/project-format-version/)~~ — **merged** → [`specs/project-format-version/`](specs/project-format-version/) ([ADR-0030](../docs/adr/0030-project-format-version.md))
- ~~[`changes/execution-lifecycle/`](changes/execution-lifecycle/)~~ — **merged** → [`specs/execution-lifecycle/`](specs/execution-lifecycle/) ([ADR-0031](../docs/adr/0031-execution-lifecycle.md))
- ~~[`changes/keymap-stewardship-shapes/`](changes/keymap-stewardship-shapes/)~~ — **merged** → [`specs/keymap-stewardship-shapes/`](specs/keymap-stewardship-shapes/) ([ADR-0028](../docs/adr/0028-keymap-stewardship-shapes.md))
- [`changes/return-and-edit-foundation/`](changes/return-and-edit-foundation/) — seeds → safe re-export → e2e
- [`changes/join-key-mapping/`](changes/join-key-mapping/) — KeyMap / NormalizeKey / near-miss ([ADR-0020](../docs/adr/0020-join-key-mapping.md))
- [`changes/app-options-recent/`](changes/app-options-recent/) — Options + Open Recent ([ADR-0021](../docs/adr/0021-app-options-recent-projects.md))
- ~~[`changes/mapping-quality-checks/`](changes/mapping-quality-checks/)~~ — **merged** → [`specs/mapping-quality-checks/`](specs/mapping-quality-checks/) ([ADR-0027](../docs/adr/0027-mapping-quality-checks.md))
- ~~[`changes/project-references/`](changes/project-references/)~~ — **merged** → [`specs/project-references/`](specs/project-references/) ([ADR-0025](../docs/adr/0025-project-references.md))
- ~~[`changes/keymap-live-bind/`](changes/keymap-live-bind/)~~ — **merged** → [`specs/keymap-live-bind/`](specs/keymap-live-bind/) ([ADR-0022](../docs/adr/0022-keymap-postgres-live-bind.md))
- ~~[`changes/dbt-setup-onboarding/`](changes/dbt-setup-onboarding/)~~ — **merged** → [`specs/dbt-setup-onboarding/`](specs/dbt-setup-onboarding/) ([ADR-0023](../docs/adr/0023-dbt-setup-onboarding.md))
- ~~[`changes/keymap-composite/`](changes/keymap-composite/)~~ — **merged** → [`specs/keymap-composite-*/`](specs/) ([ADR-0024](../docs/adr/0024-keymap-composite.md))

- ~~[`changes/unified-suggest-right/`](changes/unified-suggest-right/)~~ — **merged** → [`specs/unified-suggest-right/`](specs/unified-suggest-right/) ([ADR-0049](../docs/adr/0049-unified-suggest-right.md)); full-tuple Suggest Right, contextual multi-output Apply, verified 1–5-key cold Save/Reopen.

Review order: proposal → specs → design → tasks. Implement only after that review (`openspec apply` / agent apply).

- ~~[`changes/mapping-quality-overview/`](changes/mapping-quality-overview/)~~ — **prototype implemented**, contract merged → [`specs/mapping-quality-overview/`](specs/mapping-quality-overview/) ([ADR-0026](../docs/adr/0026-mapping-quality-overview.md))

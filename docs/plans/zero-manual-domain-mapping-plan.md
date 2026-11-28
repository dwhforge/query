# Zero Manual Domain Mapping — Ordered implementation plan

**Prerequisite:** Review/accept [audit](zero-manual-domain-mapping-audit.md) + [exception register](zero-manual-domain-mapping-exceptions.md).  
**Suspend:** Phase 1a and further domain migration until then.  
**No repository restructure. No new codegen framework. No new process/RPC layer.**

---

## Principle

> Rust domain models → ts-rs → `@dwhforge/contracts` → **direct** TypeScript consumption.  
> Manual mappers between equivalent domain models are defects until eliminated or exception-justified.

---

## Phase Z0 — Align documents (this delivery)

- [x] Audit + exception register + plan  
- [x] ADR-0056 / AGENTS.md / OpenSpec update  
- [x] Owner review (approved @ `433c5d3` with plan corrections)

---

## Phase Z1 — Wire-as-document for Project IR (eliminate toWire) — **AUTHORIZED**

**Goal:** Delete `packages/application/src/wire/toWire.ts`.

**Corrections (mandatory):**

1. Do **not** scatter Rust defaults across TS constructors. Prefer generated inbound optionality (`#[ts(optional)]` matching `#[serde(default)]`), exported Rust constants/default fixtures via existing `export-ts` bins, and/or directional inbound DTOs. No extra UUID/default RPCs.
2. **Eliminate** `migrateProject()` as domain migration — do not keep it as “soft normalize.” Exception-register any caller that cannot use Rust load/save migration.
3. Retained helpers are temporary pending ADR-0056 slices — not permanently TS-owned by purity (`targetKey`, `syncSourcesFromQueries`, identity helpers, publish rules, construction).
4. Export `PROJECT_FORMAT_VERSION` (and practical defaults) from Rust — do not hand-mirror `= 5`.
5. Reuse shared Application `hostOperations` for save/load/preview/describe touched by Z1; preserve Electron/CLI policies.
6. **No real customer projects yet** — legacy wire shapes are not sacred. Prefer natural Rust/Serde + max ts-rs; change internal RPC/TS contracts when updating all consumers together. Prefer versioned Rust migration into a canonical form over permanent dual representations. Document breaking changes before implementing; avoid purely stylistic breaks.

**Steps:**

1. Annotate serde-defaulted Rust fields for inbound TS optionality; export constants/defaults; regenerate contracts.
2. Application re-exports domain IR from `@dwhforge/contracts`; drop parallel interfaces / `source_id`.
3. Remove `migrateProject` domain path; delete `toWire.ts`; identity Host args.
4. Bridge delegates preview/describe/save to Application host ops where practical.
5. Fix Electron e2e harness cwd; verify Desktop + CLI paths.

**Exit:** Zero parallel equivalent IR; zero equivalent mappers; zero new handwritten Rust-default duplication; `toWire.ts` gone; residual exceptions explicit.

---

## Phase Z2 — Eliminate remaining type duplicates

1. Dirty delta → contracts only (X-003).  
2. PgImport registry → contracts; **GENERATE** plan/scan/commit DTOs; delete UI/Application copies (X-004).  
3. Demote UI write-refusal to messaging; Host enforces (X-009).  

---

## Phase Z3 — GENERATE remaining Host RPC surfaces

Order by call volume / drift risk:

1. Export `MatchingCapsDto` (already has TS).  
2. Matching accept/plan/retrieve/acquire + dataset matching DTOs.  
3. Join prepare/diagnostics/explain/fuzzy.  
4. PreviewResult DTO.  
5. References / export / settings as needed.  

Each slice: Rust `TS` + export bin + replace handwritten `hostTypes` / bridge interfaces + freshness CI. Prefer cohesive DTOs, not per-field RPC.

---

## Phase Z4 — Annotation / directional DTO polish

1. Fix MappingCheck optional attrs (X-015) — **done** (`Option<Vec>` ts-as).  
2. Document `root_path` skip_serializing asymmetry (X-022) — intentional; no mapper.  
3. Document identity allocation decision (X-014) — client mint retained; no UUID RPC.  
4. Document ObjectTarget pinned `#[ts(type=…)]` (X-021) — matches custom Serde; no parallel DTO.  
5. Prefer natural Rust + max generation; do not preserve legacy shapes without concrete reason.

---

## Phase Z5 — Resume domain migration (ADR-0056 Phase 1)

Only after **Z4 + [Phase 1 handoff](rust-domain-authority-phase1-handoff.md) reviewed**:

- 1a KeyMap authority; **1b Matching domain ownership + batched commit** (not RPC-only batch); 1c graph; 1d tuple Mapping.  
- New domain RPCs **must** ship with generated TS types from day one.  
- No new handwritten domain models or converters.

---

## Performance constraints (all phases)

- Prefer removing copies over adding RPCs.  
- No new processes/services/serialization hops.  
- Domain authority via coarse commands if Rust must run a transformation.  
- Preserve editor responsiveness (no sync RPC per keystroke).  

---

## Review gate

Do not implement Z1+ until this plan is accepted. Treat every leftover mapper as requiring an exception-register update if retained.

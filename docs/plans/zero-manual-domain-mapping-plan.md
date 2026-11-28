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
- [ ] Owner review  

---

## Phase Z1 — Wire-as-document for Project IR (eliminate toWire)

**Goal:** Delete `packages/application/src/wire/toWire.ts`.

1. Switch Application public IR types to `@dwhforge/contracts` (`Project`, `Workspace`, `QueryDef`, `TransformationStep`, `KeyMapDef`, `KeyMapEntry`, `ObjectTarget`, connections/sources, …).
2. Replace draft-only needs with:
   - form-local `Partial` / omit types in UI editors, **or**
   - generated Rust draft DTOs only if Host must accept incomplete documents.
3. Move authoritative migration/defaulting to Rust load/save (shrink/delete TS `migrateProject` dual logic).
4. Unify Desktop bridge + Application `hostOperations` + CLI on the same contract-typed args (no dual preview path).
5. Retarget UI `types/pipeline` re-exports to contracts.
6. Negative compile tests: incomplete **wire** payloads still fail; incomplete **form** types remain local.
7. Regression: save/load, legacy projects, references, mapping/matching smoke, Desktop + CLI.

**Exit:** Zero recursive domain converters; `toWire.ts` removed.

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

1. Fix MappingCheck optional attrs (X-015).  
2. Directional DTOs only where Serde in ≠ out (e.g. root_path policy) if Wire-as-document is insufficient.  
3. Document identity allocation decision (X-014).  

---

## Phase Z5 — Resume domain migration (ADR-0056 Phase 1)

Only after Z1 (at least) accepted:

- 1a KeyMap authority, 1b matching batch, etc.  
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

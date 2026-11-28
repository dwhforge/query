# Rust domain authority (delta)

## ADDED Requirements

### Requirement: Architectural ownership by responsibility

Logic placement SHALL follow architectural responsibility, not function size, computational cost, language convenience, or RPC granularity. Rust SHALL own domain models, identity, validation, state-transition legality, graph mutations, mapping semantics, matching decision eligibility, and semantic metrics. TypeScript Application SDK SHALL own orchestration, interoperability, and interface adaptation. React UI SHALL own presentation and user interaction. Hosts/adapters SHALL own transport and process lifecycle.

#### Scenario: Domain rule has one authoritative owner

- **WHEN** a domain invariant (for example KeyMap entry validation or matching decision acceptance) is migrated
- **THEN** Rust SHALL be the single authoritative implementation with tests at that owner
- **AND** TypeScript/UI MAY retain non-authoritative draft feedback only with explicit parity scope and an exit condition

#### Scenario: Draft validity is distinct from durable validity

- **WHEN** the user edits an incomplete JOIN draft (no keys chosen) or incomplete KeyMap draft rows
- **THEN** the UI/Application MAY stage local edits without requiring compilation on every keystroke
- **AND** durable mutations and CLI/MCP/raw Host proposals SHALL still pass authoritative Rust validation

### Requirement: Coarse typed domain commands

Transport boundaries SHALL expose cohesive domain operations. A single command MAY invoke many private Rust domain functions. Implementations SHALL NOT require synchronous Host RPC on each keystroke, per-row accept loops that re-send full candidate registries, or repeated full-project transfer when a patch suffices.

#### Scenario: Matching bulk confirm scales without O(D×B) registry re-send

- **WHEN** the user confirms multiple matching decisions in one commit plan
- **THEN** the Host SHALL accept a batched typed command that validates and plans once
- **AND** it SHALL return structured per-key outcomes / blocked reasons without treating plan as durable save

### Requirement: Strongly typed known wire contracts

Known wire representations for Project, KeyMapDef, KeyMapEntry, KeyMapDirtyDelta, PgImportRegistry and their necessary dependencies SHALL be generated from Rust (ts-rs) and verified against Serde. Opaque `unknown` placeholders for those families SHALL be eliminated. Contracts SHALL NOT depend on Application or UI.

#### Scenario: Generated freshness and fixtures

- **WHEN** CI runs contract checks
- **THEN** generated TypeScript SHALL match Rust exports
- **AND** representative Rust↔TS Serde round-trip fixtures SHALL pass, including custom ObjectTarget and skipped/default/nullable fields required for legacy project compatibility

### Requirement: Shared domain path for Desktop and CLI

Actual Desktop and CLI paths that perform the same domain mutations SHALL use the same Rust-backed domain commands. Direct Host callers (UI bridge, CLI patches, future MCP) SHALL NOT bypass domain invariants. Interface-only policies (CLI `DWHQ_ALLOW_*` opt-ins, desktop IPC isolation) MAY remain at the host boundary.

#### Scenario: UI-local domain gate cannot be the only check

- **WHEN** a KeyMap write, matching commit, or query-backed map binding is proposed via Host RPC
- **THEN** Rust SHALL enforce binding, validation, revision, and write-policy invariants regardless of whether the UI pre-checked them

### Requirement: No layout or wholesale rewrite from this change

This change SHALL NOT restructure packages/hosts and SHALL NOT perform a blanket TypeScript-to-Rust migration. Migration proceeds by reviewed vertical slices with baseline/final SHA, tests, and unresolved limitations documented per slice.

#### Scenario: Slice handoff

- **WHEN** a Phase 0 or Phase 1 slice is proposed for implementation
- **THEN** it SHALL cite baseline SHA, affected files, reuse vs new Rust ops, acceptance criteria, and regression risks
- **AND** it SHALL NOT claim all-domain completeness from static audit alone

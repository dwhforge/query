# Rust domain authority (delta)

## ADDED Requirements

### Requirement: Architectural ownership by responsibility

Logic placement SHALL follow architectural responsibility, not function size, computational cost, language convenience, or RPC granularity. Rust SHALL own domain models, identity, validation, state-transition legality, graph mutations, mapping semantics, matching decision eligibility, semantic metrics, computation, and persistence. TypeScript Application SDK SHALL own orchestration, interoperability, and interface adaptation. React UI SHALL own presentation and user interaction. Hosts/adapters SHALL own transport and process lifecycle.

#### Scenario: Domain rule has one authoritative owner

- **WHEN** a domain invariant (for example KeyMap entry validation or matching decision acceptance) is migrated
- **THEN** Rust SHALL be the single authoritative implementation with tests at that owner
- **AND** TypeScript/UI MUST NOT retain an independent authoritative implementation of that rule

#### Scenario: Draft validity is distinct from durable validity

- **WHEN** the user edits an incomplete JOIN draft (no keys chosen) or incomplete KeyMap draft rows
- **THEN** the UI/Application MAY stage local edits without requiring compilation on every keystroke
- **AND** durable mutations and CLI/MCP/raw Host proposals SHALL still pass authoritative Rust validation

### Requirement: Snapshot-based state ownership

Domain authority SHALL NOT imply Rust ownership of editable runtime snapshots. The product SHALL preserve snapshot-based editing: Application/UI MAY own editable snapshots and incomplete drafts; Rust SHALL own authoritative mutation semantics, revision validation, and durable validity. Stateful Rust editing sessions SHALL NOT be introduced unless justified by measured requirements and separately approved.

#### Scenario: Callers own snapshots

- **WHEN** Application or UI invokes a domain command
- **THEN** the caller SHALL supply the relevant snapshot or compact patch as explicit context
- **AND** the Host SHALL NOT require a long-lived Rust editing session for ordinary Query Editing

### Requirement: Coarse typed domain commands

Transport boundaries SHALL expose cohesive domain operations. A single command MAY invoke many private Rust domain functions. Implementations SHALL NOT require synchronous Host RPC on each keystroke, per-row accept loops that re-send full candidate registries, or repeated full-project transfer when a patch suffices.

#### Scenario: Matching bulk confirm scales without relocated per-decision loop

- **WHEN** the user confirms multiple matching decisions in one commit plan
- **THEN** the Host SHALL accept a batched typed command that receives shared registries once, builds reusable indexes once, validates decisions, and builds the commit plan
- **AND** it SHALL avoid repeated registry serialization, reconstruction, and unnecessary cloning
- **AND** it SHALL preserve candidate provenance, revision validation, replacement consent, and existing refusal semantics
- **AND** it SHALL return structured per-key outcomes / blocked reasons without treating plan as durable persistence

### Requirement: Strongly typed known wire and domain contracts

Known wire representations for Project, KeyMapDef, KeyMapEntry, KeyMapDirtyDelta, PgImportRegistry and their necessary dependencies SHALL be generated from Rust (ts-rs) and verified against Serde. Opaque `unknown` placeholders for those families SHALL be eliminated. All **new** structured domain RPC requests and results SHALL likewise use authoritative Rust-defined types exported via ts-rs. Public domain contracts for known structured payloads SHALL NOT use `unknown`, `any`, or generic `Record<string, unknown>`. Generic transport internals MAY remain loosely typed. Contracts SHALL NOT depend on Application or UI.

### Requirement: Zero manual domain model mapping

Wherever TypeScript and Rust represent the same semantic domain object, TypeScript consumers (Application, UI, CLI, and future MCP) SHALL use the generated contract type directly. Independently maintained TypeScript equivalents of Rust domain models SHALL NOT be kept. Manual conversion layers SHALL NOT be introduced merely to accommodate historical TypeScript definitions. The existing ts-rs generation path SHALL be maximized (including Rust-side annotations and directional DTOs where input and output differ). A new code-generation framework SHALL NOT be adopted without a demonstrated limitation of ts-rs. Residual domain mappers SHALL have an exception analysis (semantic difference, generation limitation, domain ownership, alternative, runtime cost, recommendation, acceptance tests). Conversions that perform authoritative normalization, validation, migration or state transitions SHALL be evaluated for implementation in Rust.

#### Scenario: Equivalent IR uses generated Project

- **WHEN** Application or CLI saves or previews a project document whose shape matches the Rust `Project` wire type
- **THEN** the TypeScript code SHALL type that document as the generated contract
- **AND** it SHALL NOT maintain a parallel handwritten `Project` interface requiring field-by-field conversion

#### Scenario: Incomplete editor state without a second IR

- **WHEN** the UI stages an incomplete KeyMap or JOIN draft
- **THEN** it MAY use derived Partial/form-local types or a Rust-generated draft/input contract
- **AND** it SHALL NOT redefine the entire domain model hierarchy in TypeScript

#### Scenario: Residual mapper is exceptional

- **WHEN** a domain mapping function cannot be eliminated
- **THEN** the change SHALL record an exception register entry before retaining it
- **AND** the recommendation SHALL be one of ELIMINATE, GENERATE, MOVE DOMAIN OPERATION TO RUST, or RETAIN WITH JUSTIFICATION

#### Scenario: Generated freshness and fixtures

- **WHEN** CI runs contract checks
- **THEN** generated TypeScript SHALL match Rust exports
- **AND** representative Rust↔TS Serde round-trip fixtures SHALL pass for the canonical wire representation (prefer natural Serde/ts-rs; do not retain historical shapes solely for legacy compatibility)

#### Scenario: New domain command types

- **WHEN** a new domain Host command is added
- **THEN** its request and result types SHALL be defined in Rust and exported through ts-rs
- **AND** TypeScript callers SHALL consume the generated types rather than ad-hoc opaque maps

### Requirement: Temporary TypeScript duplication controls

Any retained TypeScript implementation of a migrated domain rule SHALL be explicitly non-authoritative, SHALL document the reason for retention, SHALL have parity tests against Rust, and SHALL have a defined removal condition or a justified permanent presentation-only purpose.

#### Scenario: Dual implementation during migration

- **WHEN** TypeScript retains a local check for a rule already owned by Rust
- **THEN** the code or adjacent docs SHALL mark it non-authoritative
- **AND** parity tests SHALL exist
- **AND** an exit condition or presentation-only justification SHALL be recorded

### Requirement: Shared domain path for Desktop and CLI

Actual Desktop and CLI paths that perform the same domain mutations SHALL use the same Rust-backed domain commands. Direct Host callers (UI bridge, CLI patches, future MCP) SHALL NOT bypass domain invariants. Interface-only policies (CLI `DWHQ_ALLOW_*` opt-ins, desktop IPC isolation) MAY remain at the host boundary.

#### Scenario: UI-local domain gate cannot be the only check

- **WHEN** a KeyMap write, matching commit, or query-backed map binding is proposed via Host RPC
- **THEN** Rust SHALL enforce binding, validation, revision, and write-policy invariants regardless of whether the UI pre-checked them

### Requirement: Application SDK acceptance debt remains tracked

Migration under ADR-0056 SHALL continue to track HostClient decoded-payload semantics, strong contract restoration, reusable RPC wrapper consolidation, Node Adapter lifecycle limitations, portable Electron acceptance, and outstanding regression verification. These items SHALL NOT be dropped merely because ADR-0056 supersedes Application SDK domain-authority assignments.

#### Scenario: Phase 0 carries SDK debt

- **WHEN** Phase 0 boundary work is executed
- **THEN** the change tasks SHALL include the carried Application SDK acceptance items above
- **AND** the Phase 0 report SHALL record their status or documented blockers

### Requirement: Paired performance baseline before runtime domain migration

Before runtime domain migration changes that alter HostClient, contracts, or domain RPC shapes, the project SHALL capture paired baselines against identical fixtures covering Query Editing responsiveness, Query Preview and JOIN diagnostics, Matching Commit, Mapping Save, RPC counts and transferred bytes, startup, and peak memory.

#### Scenario: Baseline precedes Phase 0 runtime edits

- **WHEN** Phase 0 begins HostClient or contract restoration work
- **THEN** baseline measurements and fixture identity SHALL already be recorded (or captured as the first Phase 0 step before those edits)
- **AND** final Phase 0 measurements SHALL be comparable to that baseline

### Requirement: No layout or wholesale rewrite from this change

This change SHALL NOT restructure packages/hosts and SHALL NOT perform a blanket TypeScript-to-Rust migration. Migration proceeds by reviewed vertical slices with baseline/final SHA, tests, and unresolved limitations documented per slice. Phase 2 SHALL NOT start under Phase 0 authorization.

#### Scenario: Slice handoff

- **WHEN** a Phase 0 or Phase 1 slice is proposed for implementation
- **THEN** it SHALL cite baseline SHA, affected files, reuse vs new Rust ops, acceptance criteria, and regression risks
- **AND** it SHALL NOT claim all-domain completeness from static audit alone

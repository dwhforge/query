# Application SDK capability (delta)

## ADDED Requirements

### Requirement: Shared application operations are host-independent

The TypeScript Application SDK SHALL expose Query Editing, project, matching, mapping, and diagnostic operations that do not import React, Electron, MCP SDK, or browser/DOM APIs, and SHALL NOT depend on the UI or Desktop packages.

#### Scenario: CLI invokes Query Editing without UI

- **WHEN** the CLI host applies `query derive` / `query join` / `query step`
- **THEN** it SHALL call Application SDK Query Editing with an explicit project snapshot
- **AND** it SHALL NOT import `@dwhforge/ui` or React

#### Scenario: Architecture CI rejects forbidden edges

- **WHEN** CI runs architecture dependency checks
- **THEN** Application→UI, CLI→UI, UI→Desktop, and Contracts→Application edges SHALL fail the build

### Requirement: HostClient injection without global platform for headless use

Headless Application entry points (CLI and tests) SHALL receive an explicit HostClient (or equivalent) and SHALL NOT require `setHostPlatform()` for invoke-only workflows.

#### Scenario: Isolated application instances

- **WHEN** two Application contexts use different HostClient fakes and project snapshots
- **THEN** mutations and invokes in one context SHALL NOT leak into the other

### Requirement: Node Adapter owns Host transport

Spawning `dwh-host`, readiness detection, framed JSON RPC, timeouts, and cleanup SHALL live in `@dwhforge/node-adapter` and SHALL NOT implement DWHQuery business workflows.

#### Scenario: Explicit host binary

- **WHEN** `DWHQ_HOST_BIN` (or adapter options) points at a host binary
- **THEN** the adapter SHALL use that path without requiring the git repository layout at runtime

### Requirement: No extra runtime boundaries from extraction

The extraction SHALL NOT add processes, HTTP hops, or serialization layers between a host and Application beyond the pre-existing Desktop IPC and Host RPC.

#### Scenario: Desktop path unchanged

- **WHEN** the Desktop host runs a preview
- **THEN** the path remains renderer → Electron main IPC → Host RPC (no new process)

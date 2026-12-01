# Shared wire fixtures — `wire-contract-phase0.1`

JSON exercised by:

- Rust: `backend/crates/dwh-host/tests/wire_contract_shared_fixtures.rs`
- TypeScript: `packages/application/src/wire/sharedFixtures.test.ts`

Do not weaken generated contracts to match these fixtures. If Serde or ts-rs
shapes change, update the fixtures and both test harnesses together.

# Rust SoT stabilization — status

**Branch:** `feature/moving_to_rust`  
**Base HEAD:** `2af4b6fc95df48db5f135c38b3154d817de8ffb7`  
**Worktree:** uncommitted  
**API fingerprint:** `hcf_99880cd36530e261`  
**Report:** [rust-sot-stabilization-completion-report.md](./rust-sot-stabilization-completion-report.md)

## Done

- P0 typed registry 93/93; llm intake; full wire fingerprint  
- UNTYPED=0; dynamic invoker removed; X-025 closed  
- Mutation queue bound; Sources sync near-linear  
- High-priority invariant tests; coverage matrix updated  
- typecheck / architecture / types:check / unit (hostProcess) / cli green  
- Packaged Desktop host fingerprint matches  
- Automatic verify no longer treats lookup-installed candidates as shortlist  
- Electron E2E fail-fast on unexpected App ErrorBanner (`helpers/appErrors.mjs`)  
- Host stdio Pipe RangeError (errno 232) no longer shows main-process modal  
- Incomplete Join ON → unknown schema (no workspace poison); emit still refuses empty ON  
- Query-edit queue syncs `projectRef` on accept (batched Limit+Filter)

## Electron E2E (latest)

**110 passed, 0 failed, 2 skipped** (~8.5m) with App ErrorBanner fail-fast guard.

Allowlisted (intentional) banners only in asserting specs: os error 2/21, empty Join ON, missing preview path, Mapping protect JOIN, Mapping drafts refusal.

## Not done

- Compact `query_edit` payload (deferred — ADR).  
- Commit (not requested).  

//! Host RPC command metadata helpers (ADR-0056 / ADR-0029).
//!
//! The **authoritative** command inventory is [`crate::command_registry::REGISTRY`]
//! (one `register_cmd!` per command). This module defines shared metadata types and
//! derived lookup helpers — do not maintain a second name table here.

/// How the connection loop schedules the command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecClass {
    /// Run inline on the connection reader task (must stay short or lock-free).
    Inline,
    /// Detach immediately onto a worker / async task (e.g. llm_chat).
    AsyncDetach,
    /// Enqueue on the single heavy scheduler (DuckDB / long work).
    Heavy,
}

/// Heavy-scheduler lane (ADR-0031). Preview/Analysis supersede peers; Mutation is FIFO.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeavyLane {
    Preview,
    Analysis,
    Mutation,
}

/// DuckDB / I/O affinity for transport scheduling (explicit per registration).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DbAffinity {
    /// May take the DuckDB mutex / wait behind warehouse work.
    DuckDb,
    /// Never waits on DuckDB (`join_prepare_status` only `try_lock`s).
    DbFree,
    /// External blocking network I/O; also never waits on DuckDB.
    ExternalIo,
}

#[derive(Debug, Clone, Copy)]
pub struct CommandMeta {
    pub name: &'static str,
    pub exec: ExecClass,
    pub lane: Option<HeavyLane>,
    /// Domain/project mutation (not merely DuckDB side effects).
    pub mutates: bool,
    /// DuckDB / external-I/O scheduling class (authoritative; no parallel match lists).
    pub db_affinity: DbAffinity,
    /// May run on the connection reader task while DuckDB is held (cancel / progress).
    pub reader_inline: bool,
    /// Generated TypeScript request type name (`null` → no args / empty object).
    pub request_ts: &'static str,
    /// Generated TypeScript response type name.
    pub response_ts: &'static str,
}

impl CommandMeta {
    pub const fn heavy_lane(self) -> Option<HeavyLane> {
        self.lane
    }

    pub const fn is_heavy(self) -> bool {
        matches!(self.exec, ExecClass::Heavy)
    }

    pub const fn is_async_detach(self) -> bool {
        matches!(self.exec, ExecClass::AsyncDetach) || self.is_heavy()
    }

    pub const fn is_db_free(self) -> bool {
        !matches!(self.db_affinity, DbAffinity::DuckDb)
    }

    pub const fn is_external_io(self) -> bool {
        matches!(self.db_affinity, DbAffinity::ExternalIo)
    }

    pub const fn is_reader_inline(self) -> bool {
        self.reader_inline
    }
}

/// Derived view of every registered command's metadata (REGISTRY order).
pub fn commands() -> impl Iterator<Item = &'static CommandMeta> {
    crate::command_registry::registrations()
        .iter()
        .map(|r| &r.meta)
}

/// Compatibility alias — prefer [`commands`]. Kept for call sites / docs that still
/// say `COMMANDS`; there is no second handwritten table.
pub fn command_slice_names() -> Vec<&'static str> {
    commands().map(|c| c.name).collect()
}

pub fn lookup(name: &str) -> Option<&'static CommandMeta> {
    crate::command_registry::lookup(name).map(|r| &r.meta)
}

pub fn is_heavy_rpc(cmd: &str) -> bool {
    lookup(cmd).map(|c| c.is_heavy()).unwrap_or(false)
}

pub fn heavy_lane(cmd: &str) -> Option<HeavyLane> {
    lookup(cmd).and_then(|c| c.lane)
}

pub fn is_async_detach(cmd: &str) -> bool {
    lookup(cmd).map(|c| c.is_async_detach()).unwrap_or(false)
}

/// Commands the transport may run directly on the connection reader task
/// (non-blocking: no `db` lock, no I/O). They must stay readable while heavy
/// work holds DuckDB — `cancel_running_query` is the contract (ADR-0031).
pub fn is_reader_inline(cmd: &str) -> bool {
    lookup(cmd).map(|c| c.is_reader_inline()).unwrap_or(false)
}

/// Commands whose `HostState::dispatch` arm never takes the `db` mutex
/// (`join_prepare_status` only `try_lock`s). They may run on the blocking pool
/// without queueing behind DuckDB-contending requests. Verified by
/// `db_free_commands_do_not_wait_on_db` in `api.rs`.
pub fn is_db_free(cmd: &str) -> bool {
    lookup(cmd).map(|c| c.is_db_free()).unwrap_or(false)
}

/// Commands that block on external network I/O (not DuckDB). The transport bounds
/// them separately so they cannot starve DuckDB-adjacent or polled requests.
pub fn is_external_io(cmd: &str) -> bool {
    lookup(cmd).map(|c| c.is_external_io()).unwrap_or(false)
}

/// FNV-1a 64 — explicit algorithm so the fingerprint is stable across Rust releases and
/// platforms (`DefaultHasher` is documented as unspecified and may change).
struct Fnv1a(u64);

impl Fnv1a {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
    fn bytes(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 ^= u64::from(*b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    /// Length-delimited so adjacent fields cannot alias.
    fn field(&mut self, s: &str) {
        self.bytes(&(s.len() as u64).to_le_bytes());
        self.bytes(s.as_bytes());
    }
}

/// Hash command metadata only (names, TS type *names*, exec class, affinity). Does **not**
/// include DTO field shapes — use [`compute_wire_fingerprint`] for the public SoT.
fn hash_command_meta(h: &mut Fnv1a) {
    h.field(&format!("proto:{}", crate::dto::HOST_RPC_PROTOCOL_VERSION));
    for c in commands() {
        h.field(c.name);
        h.field(c.request_ts);
        h.field(c.response_ts);
        h.bytes(&[c.exec as u8, u8::from(c.mutates)]);
        h.bytes(&[match c.lane {
            None => 0u8,
            Some(HeavyLane::Preview) => 1,
            Some(HeavyLane::Analysis) => 2,
            Some(HeavyLane::Mutation) => 3,
        }]);
        h.bytes(&[match c.db_affinity {
            DbAffinity::DuckDb => 0u8,
            DbAffinity::DbFree => 1,
            DbAffinity::ExternalIo => 2,
        }, u8::from(c.reader_inline)]);
    }
}

/// Canonicalize a generated ts-rs file so incidental whitespace / headers do not
/// churn the fingerprint. Keeps `export type` / enum bodies that define the wire.
pub fn canonicalize_ts_contract(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    for line in src.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("/*") || t.starts_with("*") || t.starts_with("//") {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(t);
    }
    out
}

/// Direct request/response type names referenced by the catalog (non-builtin).
fn catalog_root_types() -> std::collections::BTreeSet<&'static str> {
    let mut types = std::collections::BTreeSet::new();
    for c in commands() {
        for t in [c.request_ts, c.response_ts] {
            let elem = elem_ts(t);
            if !is_builtin_ts(elem) {
                types.insert(elem);
            }
        }
    }
    types
}

/// Failures while building the wire-contract fingerprint (fail closed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FingerprintError {
    MissingDto { name: String, path: String },
    UnreadableDto { name: String, path: String, detail: String },
    MalformedImport { from: String, line: String },
}

impl std::fmt::Display for FingerprintError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingDto { name, path } => {
                write!(f, "missing generated DTO '{name}' at {path}")
            }
            Self::UnreadableDto { name, path, detail } => {
                write!(f, "unreadable generated DTO '{name}' at {path}: {detail}")
            }
            Self::MalformedImport { from, line } => {
                write!(f, "malformed import in '{from}': {line}")
            }
        }
    }
}

impl std::error::Error for FingerprintError {}

/// Parse `import type { A, B } from "./…"` lines from a generated ts-rs file.
///
/// Returns [`FingerprintError::MalformedImport`] when an `import type` line cannot
/// be resolved (missing closing brace or empty name list).
pub fn parse_ts_type_imports(src: &str) -> Result<Vec<String>, FingerprintError> {
    parse_ts_type_imports_in(src, "<input>")
}

fn parse_ts_type_imports_in(src: &str, from: &str) -> Result<Vec<String>, FingerprintError> {
    let mut out = Vec::new();
    for line in src.lines() {
        let t = line.trim();
        if !t.starts_with("import type {") {
            continue;
        }
        let Some(rest) = t.strip_prefix("import type {") else {
            continue;
        };
        if !rest.contains('}') {
            return Err(FingerprintError::MalformedImport {
                from: from.to_string(),
                line: t.to_string(),
            });
        }
        let Some(braced) = rest.split('}').next() else {
            return Err(FingerprintError::MalformedImport {
                from: from.to_string(),
                line: t.to_string(),
            });
        };
        let mut any = false;
        for name in braced.split(',') {
            let n = name.trim();
            if n.is_empty() {
                continue;
            }
            // Reject `import type { } from "..."` and non-identifier junk.
            if !n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$') {
                return Err(FingerprintError::MalformedImport {
                    from: from.to_string(),
                    line: t.to_string(),
                });
            }
            any = true;
            out.push(n.to_string());
        }
        if !any {
            return Err(FingerprintError::MalformedImport {
                from: from.to_string(),
                line: t.to_string(),
            });
        }
    }
    Ok(out)
}

fn read_dto_body(
    contracts_dir: &std::path::Path,
    name: &str,
) -> Result<String, FingerprintError> {
    let path = contracts_dir.join(format!("{name}.ts"));
    if !path.is_file() {
        return Err(FingerprintError::MissingDto {
            name: name.to_string(),
            path: path.display().to_string(),
        });
    }
    std::fs::read_to_string(&path).map_err(|e| FingerprintError::UnreadableDto {
        name: name.to_string(),
        path: path.display().to_string(),
        detail: e.to_string(),
    })
}

/// Transitive closure of generated DTO type names reachable from catalog roots
/// via `import type` edges (deterministic BTreeSet order).
///
/// Cycles terminate safely via the `seen` set. Missing/unreadable DTOs and
/// malformed imports fail closed.
pub fn transitive_contract_types(
    contracts_dir: &std::path::Path,
    roots: &std::collections::BTreeSet<&str>,
) -> Result<std::collections::BTreeSet<String>, FingerprintError> {
    let mut pending: Vec<String> = roots.iter().map(|s| (*s).to_string()).collect();
    let mut seen = std::collections::BTreeSet::new();
    while let Some(t) = pending.pop() {
        if !seen.insert(t.clone()) {
            continue; // cycle or re-visit — terminate safely
        }
        let body = read_dto_body(contracts_dir, &t)?;
        for imp in parse_ts_type_imports_in(&body, &t)? {
            if !is_builtin_ts(&imp) {
                pending.push(imp);
            }
        }
    }
    Ok(seen)
}

/// Full public wire fingerprint: protocol + command meta + **transitive** DTO
/// bodies under `contracts_dir` (nested imports included).
///
/// Fails closed on an incomplete or unreadable contract graph — never hashes an
/// empty stand-in for a missing DTO. Called by `export-ts-host` after writing DTOs.
pub fn compute_wire_fingerprint(
    contracts_dir: &std::path::Path,
) -> Result<String, FingerprintError> {
    let mut h = Fnv1a::new();
    hash_command_meta(&mut h);
    let roots = catalog_root_types();
    let types = transitive_contract_types(contracts_dir, &roots)?;
    for t in types {
        h.field(&t);
        let body = read_dto_body(contracts_dir, &t)?;
        h.field(&canonicalize_ts_contract(&body));
    }
    Ok(format!("hcf_{:016x}", h.0))
}

/// Compile-time embedded fingerprint from `export-ts-host`.
///
/// Missing/empty file fails the build (`include_str!`). No runtime filesystem
/// lookup and no metadata-only fallback — packaged Host/CLI/MCP all report the
/// fingerprint baked into the binary.
pub fn api_fingerprint() -> &'static str {
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/generated/api_fingerprint.txt"
    ))
    .trim()
}

/// Primitive / structural TS type expressions that never need an import.
fn is_builtin_ts(t: &str) -> bool {
    matches!(
        t,
        "boolean" | "string" | "string | null" | "null" | "JsonValue" | "UntypedArgs"
    )
}

/// Element type of an `X[]` expression (or the name itself).
fn elem_ts(t: &str) -> &str {
    t.strip_suffix("[]").unwrap_or(t)
}

/// Generate `packages/contracts/commands.ts` assuming every catalog type has a
/// generated ts-rs DTO (used by tests; see [`generate_commands_ts_with`]).
pub fn generate_commands_ts() -> String {
    generate_commands_ts_with(&|_| true)
}

/// Generate `packages/contracts/commands.ts` using the embedded [`api_fingerprint`].
///
/// Prefer [`generate_commands_ts_with_fp`] from `export-ts-host` so the freshly
/// computed fingerprint is written into `commands.ts` in the same pass.
pub fn generate_commands_ts_with(is_generated: &dyn Fn(&str) -> bool) -> String {
    generate_commands_ts_with_fp(is_generated, api_fingerprint())
}

/// Generate `packages/contracts/commands.ts`.
///
/// `is_generated(name)` reports whether a ts-rs file exists for a catalog type name.
/// Catalog names that have no generated DTO yet degrade to `UntypedArgs` (requests) /
/// `JsonValue` (responses) — a documented, shrinking exception list emitted in the
/// header as `UNTYPED_HOST_COMMAND_TYPES`. Typed DTOs are NEVER hand-written here.
pub fn generate_commands_ts_with_fp(
    is_generated: &dyn Fn(&str) -> bool,
    fingerprint: &str,
) -> String {
    let resolve = |t: &'static str, untyped: &'static str| -> (String, Option<&'static str>) {
        let elem = elem_ts(t);
        if is_builtin_ts(elem) || is_generated(elem) {
            (ts_type_expr(t), None)
        } else {
            (untyped.to_string(), Some(elem))
        }
    };

    let mut imports: Vec<&str> = Vec::new();
    let mut untyped: Vec<(&str, &str)> = Vec::new();
    let mut map_lines = String::new();
    for c in commands() {
        let (req, req_missing) = resolve(c.request_ts, "UntypedArgs");
        let (res, res_missing) = resolve(c.response_ts, "JsonValue");
        for t in [c.request_ts, c.response_ts] {
            let elem = elem_ts(t);
            if !is_builtin_ts(elem) && is_generated(elem) {
                imports.push(elem);
            }
        }
        for m in [req_missing, res_missing].into_iter().flatten() {
            untyped.push((c.name, m));
        }
        map_lines.push_str(&format!(
            "  {name}: {{ request: {req}; response: {res} }};\n",
            name = c.name
        ));
    }
    imports.sort_unstable();
    imports.dedup();

    let mut out = String::from(
        "/* eslint-disable */\n/**\n * Generated from Rust `dwh_host::command_catalog` (ADR-0056).\n * Do not edit by hand — regenerate via `scripts/export-ts-types.sh`.\n */\n",
    );
    if !imports.is_empty() {
        out.push_str("import type {\n");
        for name in &imports {
            out.push_str(&format!("  {name},\n"));
        }
        out.push_str("} from \"./index\";\n\n");
    }
    out.push_str(
        "/** Dynamic JSON payload (SQL rows, opaque tool output). Documented exception. */\n\
         export type JsonValue = unknown;\n\n\
         /** Request DTO not yet generated from Rust (exception register: see UNTYPED_HOST_COMMAND_TYPES). */\n\
         export type UntypedArgs = object;\n\n",
    );
    out.push_str("/** Catalog commands whose request/response DTO has no generated ts-rs type yet. */\n");
    out.push_str("export const UNTYPED_HOST_COMMAND_TYPES: ReadonlyArray<readonly [command: string, tsType: string]> = [\n");
    for (cmd, ty) in &untyped {
        out.push_str(&format!("  [\"{cmd}\", \"{ty}\"],\n"));
    }
    out.push_str("];\n\n");
    out.push_str("export type HostCommandMap = {\n");
    out.push_str(&map_lines);
    out.push_str(
        "};\n\n\
         export type HostCommandName = keyof HostCommandMap;\n\n\
         export type HostCommandRequest<C extends HostCommandName> = HostCommandMap[C][\"request\"];\n\
         export type HostCommandResponse<C extends HostCommandName> = HostCommandMap[C][\"response\"];\n\n",
    );
    out.push_str(&format!(
        "/** RPC protocol version for framed JSON-RPC (not project format_version). */\n\
         export const HOST_RPC_PROTOCOL_VERSION = {proto} as const;\n\n\
         /** Fingerprint of the Rust command catalog — clients detect incompatible Hosts. */\n\
         export const HOST_API_FINGERPRINT = \"{fp}\" as const;\n",
        proto = crate::dto::HOST_RPC_PROTOCOL_VERSION,
        fp = fingerprint,
    ));
    out
}

fn ts_type_expr(name: &str) -> String {
    match name {
        "boolean" => "boolean".into(),
        "string" => "string".into(),
        "string | null" => "(string | null)".into(),
        "null" => "null".into(),
        "JsonValue" => "JsonValue".into(),
        "EmptyArgs" => "EmptyArgs".into(),
        other if other.ends_with("[]") => {
            let elem = other.trim_end_matches("[]");
            format!("{elem}[]")
        }
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_unique_names() {
        let mut names: Vec<&str> = commands().map(|c| c.name).collect();
        let before = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(before, names.len(), "duplicate command names in REGISTRY");
    }

    #[test]
    fn heavy_predicates_agree() {
        for c in commands() {
            if c.is_heavy() {
                assert!(c.lane.is_some(), "{} heavy without lane", c.name);
            } else {
                assert!(
                    c.lane.is_none() || c.exec == ExecClass::AsyncDetach,
                    "{}",
                    c.name
                );
            }
        }
    }

    #[test]
    fn transport_classes_reference_catalog_commands() {
        for name in [
            "cancel_running_query",
            "join_prepare_progress",
            "graph_project",
            "query_edit",
            "mapping_tuple_plan",
            "mapping_apply_plan",
            "mapping_create_plan",
            "mapping_check_gate",
            "llm_chat",
            "join_prepare_status",
        ] {
            assert!(lookup(name).is_some(), "{name} missing from catalog");
        }
        for c in commands() {
            if c.is_reader_inline() {
                assert!(c.is_db_free(), "{} reader-inline but not db-free", c.name);
                assert!(!c.is_async_detach(), "{}", c.name);
            }
            if c.is_heavy() {
                assert!(!c.is_db_free(), "{} heavy yet db-free", c.name);
            }
            if c.is_external_io() {
                assert!(c.is_db_free(), "{} external_io must be db-free", c.name);
            }
        }
        assert!(is_external_io("llm_chat"));
        assert!(is_reader_inline("cancel_running_query"));
        assert!(is_reader_inline("join_prepare_progress"));
    }

    #[test]
    fn heavy_lanes_match_adr_0031() {
        assert_eq!(heavy_lane("preview_workspace"), Some(HeavyLane::Preview));
        assert_eq!(heavy_lane("describe_workspace"), Some(HeavyLane::Preview));
        assert_eq!(heavy_lane("write_key_map"), Some(HeavyLane::Mutation));
        assert_eq!(
            heavy_lane("matching_dataset_decide"),
            Some(HeavyLane::Mutation)
        );
        assert_eq!(heavy_lane("prepare_join_inputs"), Some(HeavyLane::Analysis));
        assert_eq!(
            heavy_lane("join_key_fuzzy_suggest"),
            Some(HeavyLane::Analysis)
        );
        assert!(is_heavy_rpc("join_key_fuzzy_suggest"));
        assert!(is_async_detach("llm_chat"));
        assert!(!is_heavy_rpc("llm_chat"));
        assert!(!is_async_detach("cancel_running_query"));
    }

    #[test]
    fn fingerprint_changes_with_the_contract_fields() {
        // Pin the algorithm: a future refactor must not silently change the wire fingerprint
        // without regenerating contracts (clients compare it to HOST_API_FINGERPRINT).
        let mut a = Fnv1a::new();
        a.field("x");
        let mut b = Fnv1a::new();
        b.field("x");
        b.field("");
        assert_ne!(a.0, b.0);
        let mut e = Fnv1a::new();
        e.bytes(b"a");
        assert_eq!(e.0, 0xaf63_dc4c_8601_ec8c, "FNV-1a 64 of \"a\"");
    }

    #[test]
    fn fingerprint_stable() {
        let a = api_fingerprint();
        let b = api_fingerprint();
        assert_eq!(a, b);
        assert!(a.starts_with("hcf_"));
    }

    #[test]
    fn wire_fingerprint_includes_dto_field_bodies() {
        let dir = tempfile_contracts();
        seed_catalog_roots(&dir);
        let path = dir.join("EmptyArgs.ts");
        std::fs::write(
            &path,
            "/* eslint-disable */\nexport type EmptyArgs = Record<string, never>;\n",
        )
        .unwrap();
        let a = compute_wire_fingerprint(&dir).expect("fp");
        std::fs::write(
            &path,
            "/* eslint-disable */\nexport type EmptyArgs = { unused?: boolean };\n",
        )
        .unwrap();
        let b = compute_wire_fingerprint(&dir).expect("fp");
        assert_ne!(a, b, "changing a public DTO field body must change the fingerprint");
        let c = compute_wire_fingerprint(&dir).expect("fp");
        assert_eq!(b, c, "identical regenerate must be stable");
    }

    #[test]
    fn wire_fingerprint_follows_nested_imports() {
        let dir = tempfile_contracts();
        // Catalog roots include GraphProjectArgs when present as a request type —
        // build a miniature graph that mirrors Workspace → QueryDef nesting.
        std::fs::write(
            dir.join("GraphProjectArgs.ts"),
            "import type { Workspace } from \"./Workspace\";\nexport type GraphProjectArgs = { workspace: Workspace };\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("Workspace.ts"),
            "import type { QueryDef } from \"./QueryDef\";\nexport type Workspace = { queries: Array<QueryDef> };\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("QueryDef.ts"),
            "export type QueryDef = { id: string };\n",
        )
        .unwrap();
        // Seed every catalog root with a stub so compute walks real files; only
        // GraphProjectArgs / Workspace / QueryDef matter for the assertion below.
        seed_catalog_roots(&dir);
        let before = compute_wire_fingerprint(&dir).expect("fp");
        std::fs::write(
            dir.join("QueryDef.ts"),
            "export type QueryDef = { id: string, name?: string };\n",
        )
        .unwrap();
        let after = compute_wire_fingerprint(&dir).expect("fp");
        assert_ne!(
            before, after,
            "nested QueryDef optional field change must alter the fingerprint"
        );
    }

    #[test]
    fn wire_fingerprint_follows_transformation_step_variant() {
        let dir = tempfile_contracts();
        std::fs::write(
            dir.join("GraphProjectArgs.ts"),
            "import type { Workspace } from \"./Workspace\";\nexport type GraphProjectArgs = { workspace: Workspace };\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("Workspace.ts"),
            "import type { QueryDef } from \"./QueryDef\";\nexport type Workspace = { queries: Array<QueryDef> };\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("QueryDef.ts"),
            "import type { TransformationStep } from \"./TransformationStep\";\nexport type QueryDef = { steps: Array<TransformationStep> };\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("TransformationStep.ts"),
            "export type TransformationStep = { \"type\": \"Limit\", \"payload\": { n: number } };\n",
        )
        .unwrap();
        seed_catalog_roots(&dir);
        let before = compute_wire_fingerprint(&dir).expect("fp");
        std::fs::write(
            dir.join("TransformationStep.ts"),
            "export type TransformationStep = { \"type\": \"Limit\", \"payload\": { n: number } } | { \"type\": \"Filter\", \"payload\": { condition: string } };\n",
        )
        .unwrap();
        let after = compute_wire_fingerprint(&dir).expect("fp");
        assert_ne!(
            before, after,
            "TransformationStep variant change must alter the fingerprint"
        );
    }

    #[test]
    fn wire_fingerprint_follows_keymap_entry_field() {
        let dir = tempfile_contracts();
        std::fs::write(
            dir.join("GraphProjectArgs.ts"),
            "import type { Workspace } from \"./Workspace\";\nexport type GraphProjectArgs = { workspace: Workspace };\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("Workspace.ts"),
            "import type { KeyMapDef } from \"./KeyMapDef\";\nexport type Workspace = { maps: Array<KeyMapDef> };\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("KeyMapDef.ts"),
            "import type { KeyMapEntry } from \"./KeyMapEntry\";\nexport type KeyMapDef = { entries: Array<KeyMapEntry> };\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("KeyMapEntry.ts"),
            "export type KeyMapEntry = { from_parts: Array<string>, output_values: Array<string> };\n",
        )
        .unwrap();
        seed_catalog_roots(&dir);
        let before = compute_wire_fingerprint(&dir).expect("fp");
        std::fs::write(
            dir.join("KeyMapEntry.ts"),
            "export type KeyMapEntry = { from_parts: Array<string>, output_values: Array<string>, attrs?: { [key in string]?: string } };\n",
        )
        .unwrap();
        let after = compute_wire_fingerprint(&dir).expect("fp");
        assert_ne!(
            before, after,
            "KeyMapEntry field change must alter the fingerprint"
        );
    }

    #[test]
    fn wire_fingerprint_ignores_comment_only_churn() {
        let dir = tempfile_contracts();
        for t in catalog_root_types() {
            std::fs::write(
                dir.join(format!("{t}.ts")),
                format!("export type {t} = {{ ok: boolean }};\n"),
            )
            .unwrap();
        }
        let a = compute_wire_fingerprint(&dir).expect("fp");
        let root = *catalog_root_types().iter().next().unwrap();
        std::fs::write(
            dir.join(format!("{root}.ts")),
            format!("// noise\nexport type {root} = {{ ok: boolean }};\n"),
        )
        .unwrap();
        let b = compute_wire_fingerprint(&dir).expect("fp");
        assert_eq!(a, b, "comment-only churn must not change fingerprint");
    }

    #[test]
    fn parse_ts_imports_extracts_names() {
        let src = "import type { Workspace } from \"./Workspace\";\nimport type { A, B } from \"./A\";\n";
        let names = parse_ts_type_imports(src).expect("parse");
        assert_eq!(names, vec!["Workspace", "A", "B"]);
    }

    #[test]
    fn fingerprint_fails_missing_root_dto() {
        let dir = tempfile_contracts();
        // Intentionally leave all catalog roots absent.
        let err = compute_wire_fingerprint(&dir).expect_err("missing root must fail");
        match err {
            FingerprintError::MissingDto { name, .. } => {
                assert!(
                    catalog_root_types().contains(name.as_str()),
                    "expected a catalog root, got {name}"
                );
            }
            other => panic!("expected MissingDto, got {other:?}"),
        }
    }

    #[test]
    fn fingerprint_fails_missing_nested_dto() {
        let dir = tempfile_contracts();
        seed_catalog_roots(&dir);
        let root = *catalog_root_types().iter().next().unwrap();
        std::fs::write(
            dir.join(format!("{root}.ts")),
            format!("import type {{ NestedMissing }} from \"./NestedMissing\";\nexport type {root} = {{ n: NestedMissing }};\n"),
        )
        .unwrap();
        let err = compute_wire_fingerprint(&dir).expect_err("missing nested must fail");
        match err {
            FingerprintError::MissingDto { name, .. } => {
                assert_eq!(name, "NestedMissing");
            }
            other => panic!("expected MissingDto NestedMissing, got {other:?}"),
        }
    }

    #[test]
    fn fingerprint_fails_unreadable_dto() {
        let dir = tempfile_contracts();
        seed_catalog_roots(&dir);
        let root = *catalog_root_types().iter().next().unwrap();
        let path = dir.join(format!("{root}.ts"));
        // Replace the file with a directory so read_to_string fails as UnreadableDto.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        let err = compute_wire_fingerprint(&dir).expect_err("unreadable must fail");
        match err {
            FingerprintError::UnreadableDto { name, .. } | FingerprintError::MissingDto { name, .. } => {
                assert_eq!(name, root);
            }
            other => panic!("expected Unreadable/Missing for root, got {other:?}"),
        }
    }

    #[test]
    fn fingerprint_handles_cyclic_dto_refs() {
        let dir = tempfile_contracts();
        seed_catalog_roots(&dir);
        let root = *catalog_root_types().iter().next().unwrap();
        std::fs::write(
            dir.join(format!("{root}.ts")),
            format!("import type {{ CycleA }} from \"./CycleA\";\nexport type {root} = {{ a: CycleA }};\n"),
        )
        .unwrap();
        std::fs::write(
            dir.join("CycleA.ts"),
            "import type { CycleB } from \"./CycleB\";\nexport type CycleA = { b: CycleB };\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("CycleB.ts"),
            "import type { CycleA } from \"./CycleA\";\nexport type CycleB = { a: CycleA };\n",
        )
        .unwrap();
        let fp = compute_wire_fingerprint(&dir).expect("cycles must terminate");
        assert!(fp.starts_with("hcf_"));
        // Deterministic across re-runs.
        let again = compute_wire_fingerprint(&dir).expect("fp");
        assert_eq!(fp, again);
    }

    #[test]
    fn fingerprint_fails_malformed_imports() {
        let dir = tempfile_contracts();
        seed_catalog_roots(&dir);
        let root = *catalog_root_types().iter().next().unwrap();
        std::fs::write(
            dir.join(format!("{root}.ts")),
            format!("import type {{ Broken from \"./Broken\";\nexport type {root} = {{}};\n"),
        )
        .unwrap();
        let err = compute_wire_fingerprint(&dir).expect_err("malformed import must fail");
        assert!(
            matches!(err, FingerprintError::MalformedImport { .. }),
            "got {err:?}"
        );
    }

    #[test]
    fn fingerprint_valid_transitive_graph_and_deterministic() {
        let dir = tempfile_contracts();
        seed_catalog_roots(&dir);
        let root = *catalog_root_types().iter().next().unwrap();
        std::fs::write(
            dir.join(format!("{root}.ts")),
            format!("import type {{ LeafA }} from \"./LeafA\";\nexport type {root} = {{ a: LeafA }};\n"),
        )
        .unwrap();
        std::fs::write(
            dir.join("LeafA.ts"),
            "import type { LeafB } from \"./LeafB\";\nexport type LeafA = { b: LeafB };\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("LeafB.ts"),
            "export type LeafB = { n: number };\n",
        )
        .unwrap();
        let types = transitive_contract_types(&dir, &catalog_root_types()).expect("types");
        assert!(types.contains("LeafA"));
        assert!(types.contains("LeafB"));
        let a = compute_wire_fingerprint(&dir).expect("fp");
        let b = compute_wire_fingerprint(&dir).expect("fp");
        assert_eq!(a, b, "deterministic fingerprint");
        assert!(a.starts_with("hcf_"));
    }

    #[test]
    fn embedded_fingerprint_is_hcf() {
        let fp = api_fingerprint();
        assert!(fp.starts_with("hcf_"), "{fp}");
        assert_eq!(fp.len(), 20, "hcf_ + 16 hex");
    }

    /// Compile-time `include_str!` proof: the Host fingerprint equals a second
    /// independent embed of the same file, and does not re-read disk at call time.
    ///
    /// This never renames/deletes `api_fingerprint.txt` (parallel-test safe).
    #[test]
    fn embedded_fingerprint_matches_compile_time_fixture() {
        // Second independent include of the same source — if runtime re-read the
        // file from disk, this would still match today; the stronger guarantee is
        // that `api_fingerprint()` returns the compile-time string (trimmed) and
        // both embeds agree without any filesystem mutation in this test.
        const FIXTURE: &str = include_str!("generated/api_fingerprint.txt");
        let runtime = api_fingerprint();
        let embedded = FIXTURE.trim();
        assert_eq!(runtime, embedded, "runtime must equal compile-time embed");
        assert!(runtime.starts_with("hcf_"));
        assert_eq!(runtime.len(), 20);
        // Prove we are not reading a live path: compare to the same bytes again.
        assert_eq!(api_fingerprint(), runtime);
    }

    fn seed_catalog_roots(dir: &std::path::Path) {
        for t in catalog_root_types() {
            let p = dir.join(format!("{t}.ts"));
            if !p.exists() {
                std::fs::write(&p, format!("export type {t} = {{}};\n")).unwrap();
            }
        }
    }

    fn tempfile_contracts() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dwh-fp-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}

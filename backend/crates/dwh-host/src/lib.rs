pub mod api;
pub mod atomic_fs;
pub mod command_catalog;
pub mod command_registry;
pub mod commands;
pub mod connections_io;
pub mod dbt_setup;
pub mod demo_help_labs;
pub mod demo_keymap_labs;
pub mod demo_mapping_quality;
pub mod dto;
pub mod error;
pub mod handlers;
pub mod heavy_scheduler;
pub mod llm;
pub mod matching_run_cache;
pub mod resource_gate;
pub mod secrets_io;
pub mod settings_io;
pub mod ts_wire;
pub mod wire_dto;

pub use error::{HostError, RpcError};

pub use api::{configure_paths, HostState};
pub use command_catalog::{
    api_fingerprint, commands, compute_wire_fingerprint, generate_commands_ts,
    generate_commands_ts_with, generate_commands_ts_with_fp, lookup, FingerprintError,
};
pub use dto::{EmptyArgs, GraphProjectArgs, HostApiInfo, HOST_RPC_PROTOCOL_VERSION};
pub use matching_run_cache::{
    MatchingRunCache, MatchingRunCacheError, MATCHING_RUN_CACHE_MAX_BYTES,
    MATCHING_RUN_CACHE_MAX_RUNS,
};
pub use settings_io::AppSettings;

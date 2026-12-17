//! Saturn Launcher core.
//!
//! Services kept separate so each can be tested without a window:
//!   `auth`    — offline identity, deterministic UUIDs
//!   `config`  — the saved settings a double-click reads
//!   `version` — read and flatten a version profile out of `.minecraft`
//!   `launch`  — build the command line and spawn the JVM
//!   `native`  — spawn a native Rust engine instead of Java
//!   `server`  — unauthenticated status ping
//!   `install` — the "not installed yet" path: fetch metadata + libraries, verify,
//!               then prepare; answers readiness without touching the network

// Share only the serde settings contract, not the engine's renderer or runtime.
#[path = "../../../saturn/crates/saturn-client-render/src/addon_config.rs"]
pub mod addon_config;
pub mod auth;
pub mod saturn_addons;
pub mod discord_presence;
pub mod catalog;
pub mod config;
pub mod graphics;
pub mod hosting;
pub mod install;
pub mod installed;
pub mod instances;
pub mod launch;
pub mod lifecycle;
pub mod loaders;
pub mod migrate;
pub mod mod_browser;
pub mod mods;
pub mod native;
pub mod native_setup;
pub mod server;
pub mod store;
pub mod update;
pub mod version;

pub use auth::{offline_uuid, offline_uuid_undashed, validate_username};
pub use config::{Config, Engine};
pub use install::{Readiness, readiness, summarize};
pub use installed::{Installed, State as InstallState};
pub use launch::{LaunchError, LaunchProfile, build_command, find_java, launch};
pub use native::{EnginePlan, Session, build_native_args, launch_native, probe_launch_api};
pub use server::{ServerStatus, ping};
pub use store::{Content, Store};
pub use version::{Loader, MinecraftDir, ResolvedVersion, VersionError};

/// `%APPDATA%\Saturn` on Windows, the platform equivalent elsewhere.
pub fn config_dir() -> std::path::PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("Saturn")
}

/// What the UI needs to know about a version before offering to launch it.
#[derive(Debug, Clone, serde::Serialize)]
pub struct VersionSummary {
    pub id: String,
    pub loader: String,
    pub java_major: Option<u32>,
    pub library_count: usize,
    pub missing_count: usize,
    pub ready: bool,
    pub missing_sample: Vec<String>,
}

impl VersionSummary {
    pub fn from_resolved(v: &ResolvedVersion) -> Self {
        Self {
            id: v.id.clone(),
            loader: v.loader.label().to_string(),
            java_major: v.java_major,
            library_count: v.libraries.len(),
            missing_count: v.missing.len(),
            ready: v.missing.is_empty(),
            missing_sample: v.missing.iter().take(5).cloned().collect(),
        }
    }
}

/// Scan an install and summarise every version that has a profile.
pub fn scan(mc: &MinecraftDir) -> Vec<VersionSummary> {
    mc.installed()
        .iter()
        .filter_map(|id| mc.resolve(id).ok())
        .map(|v| VersionSummary::from_resolved(&v))
        .collect()
}

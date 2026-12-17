//! Self-hosted servers.
//!
//! A server is a directory, a launcher jar or native binary, and a settings
//! file. This module owns the directory and the record; the sibling modules own
//! the four things that can go wrong with it — provisioning the runtime,
//! running the process, exposing it to friends, and destroying data on purpose.
//!
//! Everything here is synchronous and testable without a window: the UI spawns
//! it on a worker and only ever reads the results.

pub mod backup;
pub mod process;
pub mod props;
pub mod provision;
pub mod tunnel;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// A command with no console window of its own.
///
/// Every child this launcher starts is invisible. A console window appearing
/// mid-session looks like an intrusion, so the flag is not cosmetic.
pub fn silent(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[allow(unused_mut)]
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
}

/// Vanilla is the only kind that needs no loader, and Pumpkin is the only kind
/// that is not a JVM at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ServerKind {
    Vanilla,
    Fabric,
    Forge,
    NeoForge,
    Pumpkin,
}

impl ServerKind {
    pub const ALL: [Self; 5] = [
        Self::Vanilla,
        Self::Fabric,
        Self::Forge,
        Self::NeoForge,
        Self::Pumpkin,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Vanilla => "Vanilla",
            Self::Fabric => "Fabric",
            Self::Forge => "Forge",
            Self::NeoForge => "NeoForge",
            Self::Pumpkin => "Pumpkin",
        }
    }

    /// Stable directory prefix, so a folder is readable without the index.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Vanilla => "vanilla",
            Self::Fabric => "fabric",
            Self::Forge => "forge",
            Self::NeoForge => "neoforge",
            Self::Pumpkin => "pumpkin",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Self::Vanilla => "Mojang's server. No mods.",
            Self::Fabric => "Loader. Jars in mods.",
            Self::Forge => "Loader. Widest modpack support.",
            Self::NeoForge => "Loader. Modern Forge fork.",
            Self::Pumpkin => "Native Rust server. No Java.",
        }
    }

    /// Whether the runtime is a JVM. Pumpkin is a single executable.
    pub fn is_java(self) -> bool {
        !matches!(self, Self::Pumpkin)
    }

    /// Kinds whose launch is driven by an argument file the installer wrote,
    /// rather than a jar we can point `-jar` at.
    pub fn uses_args_file(self) -> bool {
        matches!(self, Self::Forge | Self::NeoForge)
    }

    /// Whether the user gets to pick a loader build on top of the game version.
    pub fn has_loader_version(self) -> bool {
        matches!(self, Self::Fabric | Self::Forge | Self::NeoForge)
    }
}

/// The address this machine answers on inside its own subnet.
///
/// Connecting a UDP socket sends nothing — it only asks the routing table which
/// interface would carry the packet, which is exactly the interface a friend on
/// the same wifi would reach.
pub fn lan_ip() -> Option<String> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    let address = socket.local_addr().ok()?;
    let ip = address.ip();
    if ip.is_loopback() || ip.is_unspecified() {
        return None;
    }
    Some(ip.to_string())
}

/// Every local IPv4 a client could plausibly use, most likely first. VPN
/// adapters show up here too, which is why the LAN address is a list rather
/// than a value.
pub fn lan_addresses(port: u16) -> LocalHosts {
    let mut out = Vec::new();
    if let Some(ip) = lan_ip() {
        out.push(format!("{ip}:{port}"));
    }
    let mut gateway = None;
    #[cfg(windows)]
    {
        if let Ok(output) = silent("ipconfig").output() {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("IPv4") {
                    let Some(value) = rest.split(':').nth(1) else { continue };
                    let value = value.trim();
                    if value.is_empty() {
                        continue;
                    }
                    let address = format!("{value}:{port}");
                    if !out.contains(&address) {
                        out.push(address);
                    }
                }
                if gateway.is_none() {
                    if let Some(rest) = trimmed.strip_prefix("Default Gateway") {
                        let Some(value) = rest.split(':').nth(1) else { continue };
                        let value = value.trim();
                        if value.matches('.').count() == 3 && !value.starts_with("0.") {
                            gateway = Some(value.to_string());
                        }
                    }
                }
            }
        }
    }
    if out.is_empty() {
        out.push(format!("127.0.0.1:{port}"));
    }
    LocalHosts { lan: out, gateway }
}

/// What this machine looks like from inside its own network.
#[derive(Debug, Clone, Default)]
pub struct LocalHosts {
    /// Ready-to-type `ip:port` strings.
    pub lan: Vec<String>,
    /// Router admin address, when Windows reports one.
    pub gateway: Option<String>,
}

/// The address the internet sees. Only asked for on demand, because it is the
/// one call that leaves the machine and it is not needed to host locally.
pub fn public_ip() -> Result<String, String> {
    let text = reqwest::blocking::Client::builder()
        .user_agent("Saturn-Launcher/0.1")
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?
        .get("https://api.ipify.org")
        .send()
        .map_err(|e| format!("could not reach the address service: {e}"))?
        .text()
        .map_err(|e| e.to_string())?;
    let ip = text.trim().to_string();
    if ip.parse::<std::net::IpAddr>().is_err() {
        return Err("the address service returned nothing usable".into());
    }
    Ok(ip)
}

/// One server on disk. The index stores these; the directory holds the truth.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerRecord {
    pub id: String,
    pub name: String,
    pub kind: ServerKind,
    /// Minecraft version, e.g. `1.21.4`.
    pub game_version: String,
    /// Loader build. Empty for vanilla and Pumpkin.
    #[serde(default)]
    pub loader_version: String,
    pub port: u16,
    #[serde(default = "default_memory")]
    pub memory_mb: u32,
    /// `0` means "let it use every core".
    #[serde(default)]
    pub cpu_threads: u32,
    #[serde(default)]
    pub java_major: u32,
    #[serde(default)]
    pub created: u64,
    #[serde(default)]
    pub last_started: Option<u64>,
    #[serde(default)]
    pub extra_args: Vec<String>,
}

fn default_memory() -> u32 {
    4096
}

impl ServerRecord {
    pub fn memory_args(&self) -> Vec<String> {
        let mut args = vec![
            format!("-Xms{}M", self.memory_mb.min(1024).max(512)),
            format!("-Xmx{}M", self.memory_mb.max(512)),
        ];
        if self.cpu_threads > 0 {
            args.push(format!("-XX:ActiveProcessorCount={}", self.cpu_threads));
        }
        // Aikar-style flags: they matter most on the 4–8 GB servers this
        // launcher creates, where G1's defaults thrash.
        args.extend(
            [
                "-XX:+UseG1GC",
                "-XX:+ParallelRefProcEnabled",
                "-XX:MaxGCPauseMillis=200",
                "-XX:+UnlockExperimentalVMOptions",
                "-XX:+DisableExplicitGC",
                "-XX:G1NewSizePercent=30",
                "-XX:G1MaxNewSizePercent=40",
                "-XX:G1HeapRegionSize=8M",
                "-XX:G1ReservePercent=20",
                "-Dusing.aikars.flags=https://mcflags.emc.gs",
                "-Daikars.new.flags=true",
            ]
            .map(str::to_string),
        );
        args
    }

    /// The address a friend on the same network types.
    pub fn lan_address(&self, ip: &str) -> String {
        format!("{ip}:{}", self.port)
    }

    pub fn title(&self) -> String {
        // Join only the parts that exist. A Pumpkin server has no game version
        // until it is installed, and "Pumpkin · " with a dangling separator
        // looks like a rendering fault.
        let parts: Vec<&str> = [
            self.kind.label(),
            self.game_version.as_str(),
            self.loader_version.as_str(),
        ]
        .into_iter()
        .filter(|part| !part.trim().is_empty())
        .collect();
        parts.join(" · ")
    }
}

/// `%APPDATA%\Saturn\servers`
pub fn root() -> PathBuf {
    crate::config_dir().join("servers")
}

pub fn cache_dir() -> PathBuf {
    root().join("cache")
}

pub fn tools_dir() -> PathBuf {
    crate::config_dir().join("tools")
}

pub fn dir_of(id: &str) -> PathBuf {
    root().join(id)
}

/// Ids come from disk, so they are treated as untrusted: anything that could
/// climb out of the servers root is rejected rather than joined.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The on-disk index. A missing or unreadable file is an empty list, never a
/// crash: a server that fails to parse must not take the launcher with it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ServerStore {
    #[serde(default)]
    pub servers: Vec<ServerRecord>,
}

impl ServerStore {
    pub fn load() -> Self {
        let path = root().join("index.json");
        let mut store: Self = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        store.servers.retain(|s| valid_id(&s.id));
        store
    }

    pub fn save(&self) -> Result<(), String> {
        let root = root();
        std::fs::create_dir_all(&root).map_err(|e| format!("could not create {}: {e}", root.display()))?;
        let path = root.join("index.json");
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, text).map_err(|e| format!("could not write {}: {e}", temp.display()))?;
        std::fs::rename(&temp, &path).map_err(|e| format!("could not replace {}: {e}", path.display()))?;
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&ServerRecord> {
        self.servers.iter().find(|s| s.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut ServerRecord> {
        self.servers.iter_mut().find(|s| s.id == id)
    }

    /// A folder name that cannot collide and reads like the server it holds.
    pub fn next_id(&self, name: &str, kind: ServerKind) -> String {
        let slug: String = name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
            .collect();
        let slug = slug.trim_matches('-').to_string();
        let slug = if slug.is_empty() { "server".to_string() } else { slug };
        let slug: String = slug.chars().take(28).collect();
        let base = format!("{}-{slug}", kind.slug());
        if !root().join(&base).exists() && !self.servers.iter().any(|s| s.id == base) {
            return base;
        }
        for n in 2..1000 {
            let candidate = format!("{base}-{n}");
            if !root().join(&candidate).exists() && !self.servers.iter().any(|s| s.id == candidate) {
                return candidate;
            }
        }
        format!("{base}-{}", now_secs())
    }
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// Java the game version needs. Minecraft's own metadata knows this, but a
/// table is enough to reject an 8-only machine before a 200 MB download.
pub fn java_requirement(game_version: &str) -> u32 {
    let parts: Vec<u32> = game_version
        .split(['.', '-', 'w', 'W', '_'])
        .filter_map(|p| p.parse::<u32>().ok())
        .collect();
    let (major, minor) = match parts.as_slice() {
        [major, minor, ..] => (*major, *minor),
        [major] => (*major, 0),
        _ => return 21,
    };
    if major >= 25 {
        return 25;
    }
    if major == 1 {
        match minor {
            0..=16 => 8,
            17 => 16,
            18..=19 => 17,
            20 => {
                // 20.5 moved to 21; 20.0–20.4 stayed on 17.
                if parts.get(2).copied().unwrap_or(0) >= 5 { 21 } else { 17 }
            }
            21..=24 => 21,
            _ => 25,
        }
    } else {
        21
    }
}

/// Best-effort check that a directory holds a launchable server.
pub fn looks_installed(record: &ServerRecord) -> bool {
    let dir = dir_of(&record.id);
    if record.kind == ServerKind::Pumpkin {
        return std::fs::read_dir(&dir)
            .map(|entries| {
                entries.flatten().any(|entry| {
                    let path = entry.path();
                    path.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                })
            })
            .unwrap_or(false);
    }
    if record.kind.uses_args_file() {
        return launch_args_file(record).is_some_and(|path| path.is_file());
    }
    dir.join("server.jar").is_file()
}

/// Forge and NeoForge both write `win_args.txt` next to the loader's libraries.
/// Its exact path encodes the version, so it has to be looked up rather than
/// composed once and trusted.
pub fn launch_args_file(record: &ServerRecord) -> Option<PathBuf> {
    let dir = dir_of(&record.id);
    let stem = match record.kind {
        ServerKind::Forge => format!(
            "net/minecraftforge/forge/{}-{}",
            record.game_version, record.loader_version
        ),
        ServerKind::NeoForge => format!(
            "net/neoforged/neoforge/{}",
            record.loader_version
        ),
        _ => return None,
    };
    let base = dir.join("libraries").join(&stem);
    for name in ["win_args.txt", "unix_args.txt"] {
        let candidate = base.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    // Some installers nest an extra directory level for Forge's `-` versions.
    let parent = dir.join("libraries").join(
        Path::new(&stem)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
    );
    std::fs::read_dir(parent).ok().and_then(|entries| {
        entries
            .flatten()
            .map(|e| e.path())
            .find_map(|path| {
                let candidate = path.join("win_args.txt");
                candidate.is_file().then_some(candidate)
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_requirements_follow_the_game_version() {
        assert_eq!(java_requirement("1.12.2"), 8);
        assert_eq!(java_requirement("1.16.5"), 8);
        assert_eq!(java_requirement("1.17.1"), 16);
        assert_eq!(java_requirement("1.19.2"), 17);
        assert_eq!(java_requirement("1.20.1"), 17);
        assert_eq!(java_requirement("1.20.6"), 21);
        assert_eq!(java_requirement("1.21.4"), 21);
        assert_eq!(java_requirement("26.3"), 25);
        assert_eq!(java_requirement("1.25"), 25);
        assert_eq!(java_requirement("25w06a"), 25);
    }

    #[test]
    fn memory_args_respect_the_heap_ceiling() {
        let record = ServerRecord {
            id: "x".into(),
            name: "x".into(),
            kind: ServerKind::Vanilla,
            game_version: "1.21.4".into(),
            loader_version: String::new(),
            port: 25565,
            memory_mb: 4096,
            cpu_threads: 2,
            java_major: 21,
            created: 0,
            last_started: None,
            extra_args: Vec::new(),
        };
        let args = record.memory_args();
        assert!(args.contains(&"-Xmx4096M".to_string()));
        assert!(args.contains(&"-XX:ActiveProcessorCount=2".to_string()));
    }

    #[test]
    fn ids_do_not_collide() {
        let store = ServerStore::default();
        let id = store.next_id("My Server!!", ServerKind::Fabric);
        assert_eq!(id, "fabric-my-server");
    }

    #[test]
    fn ids_stay_inside_the_servers_root() {
        assert!(valid_id("vanilla-my-server"));
        assert!(valid_id("fabric-2"));
        assert!(!valid_id("../../evil"));
        assert!(!valid_id("a/b"));
        assert!(!valid_id("a\\b"));
        assert!(!valid_id(""));
        assert!(!valid_id("UPPER"));
        assert!(!valid_id(&"x".repeat(65)));
    }
}

//! Saved launcher settings, so a double-click needs no arguments.
//!
//! The file is plain JSON, read from `%APPDATA%\Saturn\launcher.json`, or from a
//! `launcher.json` sitting next to the executable when there is one — that is
//! what keeps an installed copy self-contained. Command-line flags always win
//! over the file.

use crate::auth;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    #[default]
    Auto,
    Java,
    Native,
}

impl Engine {
    pub fn label(self) -> &'static str {
        match self {
            Engine::Auto => "auto",
            Engine::Java => "java",
            Engine::Native => "native",
        }
    }

    pub fn parse(text: &str) -> Option<Engine> {
        match text.to_ascii_lowercase().as_str() {
            "auto" => Some(Engine::Auto),
            "java" => Some(Engine::Java),
            "native" => Some(Engine::Native),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub username: String,
    /// Play without Mojang authentication. The server has to run with
    /// `online-mode=false`; an online-mode server will refuse this identity.
    pub offline: bool,
    /// Empty means derived from the offline UUID.
    pub access_token: String,
    pub engine: Engine,
    pub version: String,
    pub server: Option<String>,
    /// A `saves/` folder name to open straight away (native engine only).
    pub world: Option<String>,
    pub memory_mb: u32,
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    pub game_dir: Option<PathBuf>,
    pub client: Option<PathBuf>,
    pub resources: Option<PathBuf>,
    /// The embedded runtime bundle (`native_setup::bundle_id`) that installed
    /// `client`. A different id means this launcher ships a newer client and
    /// setup must replace the old one before Play.
    pub runtime: String,
    pub instance: Option<PathBuf>,
    pub java_path: Option<PathBuf>,
    pub jvm_args: Vec<String>,
    pub engine_args: Vec<String>,
    /// Native renderer only; Java chooses its graphics backend in-game.
    pub renderer: String,
    pub reduced_motion: bool,
    pub interface_scale: u32,
    pub compact_sidebar: bool,
    pub hide_while_playing: bool,
    pub ambient_motion: bool,
    pub discord_invite: String,
    /// Discord Rich Presence ("Playing Saturn"): the launcher owns it for the
    /// whole session, both while its window is open and while a game runs.
    pub discord_presence: bool,
    /// A Discord application registered as "Saturn"; blank uses the built-in id.
    /// Discord shows the registered application's name, so this is what makes
    /// the profile read "Playing Saturn" rather than the preset's name.
    pub discord_app_id: String,
    pub download_workers: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            username: "Player".into(),
            offline: true,
            access_token: String::new(),
            engine: Engine::Auto,
            version: String::new(),
            server: None,
            world: None,
            memory_mb: 4096,
            width: 1280,
            height: 720,
            fullscreen: false,
            game_dir: None,
            client: None,
            resources: None,
            runtime: String::new(),
            instance: None,
            java_path: None,
            jvm_args: Vec::new(),
            engine_args: Vec::new(),
            renderer: "auto".into(),
            reduced_motion: false,
            interface_scale: 100,
            compact_sidebar: false,
            hide_while_playing: true,
            ambient_motion: false,
            discord_invite: "https://discord.gg/9CZaCp73F3".into(),
            discord_presence: true,
            discord_app_id: String::new(),
            download_workers: 4,
        }
    }
}

impl Config {
    pub fn file() -> PathBuf {
        if let Some(p) = std::env::var_os("SATURN_CONFIG").filter(|v| !v.is_empty()) {
            return PathBuf::from(p);
        }
        let beside_exe = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("launcher.json")));
        if beside_exe.as_ref().is_some_and(|p| p.is_file()) {
            return beside_exe.unwrap();
        }
        crate::config_dir().join("launcher.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::file())
    }

    fn load_from(path: &Path) -> Self {
        read_json(path)
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default()
    }

    /// The file inside an instance folder that makes it a profile.
    pub const PROFILE: &'static str = "saturn-profile.json";

    /// Merge launch overrides with machine defaults. Launcher preferences are
    /// always global, and neither a stale selection nor a stale version in a
    /// profile can override the requested folder's identity.
    pub fn for_instance(dir: &Path) -> Self {
        Self::for_instance_from(dir, &Self::file())
    }

    fn for_instance_from(dir: &Path, global: &Path) -> Self {
        let base = Self::load_from(global);
        if dir.as_os_str().is_empty() {
            return Self {
                instance: None,
                ..base
            };
        }
        let mut patch = read_json(&dir.join(Self::PROFILE))
            .filter(serde_json::Value::is_object)
            .unwrap_or_else(|| serde_json::json!({}));
        if let Some(map) = patch.as_object_mut() {
            for key in LAUNCHER_PREFERENCES {
                map.remove(*key);
            }
        }
        let base_value = serde_json::to_value(&base).unwrap_or_default();
        let mut cfg: Self = serde_json::from_value(overlay(&base_value, &patch)).unwrap_or(base);
        cfg.instance = Some(dir.to_path_buf());
        let binding = crate::instances::read_binding(dir);
        if !binding.version.is_empty() {
            cfg.version = binding.version;
        } else if patch
            .get("version")
            .and_then(serde_json::Value::as_str)
            .is_none()
        {
            let root = crate::Store::open().instances();
            if dir.parent().and_then(Path::parent) == Some(root.as_path()) {
                if let Some(version) = dir
                    .parent()
                    .and_then(Path::file_name)
                    .and_then(|name| name.to_str())
                {
                    cfg.version = version.to_owned();
                }
            }
        }
        cfg
    }

    /// Save only launch overrides and explicit identity, never UI preferences.
    pub fn save_profile_for(&self, dir: &Path) -> Result<PathBuf, String> {
        self.save_profile_with_base(dir, &Self::file())
    }

    fn save_profile_with_base(&self, dir: &Path, global: &Path) -> Result<PathBuf, String> {
        if dir.as_os_str().is_empty() {
            return Err("a profile needs a folder".into());
        }
        self.validate_launch_preferences()?;
        let full = serde_json::to_value(self).map_err(|e| e.to_string())?;
        let base = serde_json::to_value(Self::load_from(global)).map_err(|e| e.to_string())?;
        let path = dir.join(Self::PROFILE);
        let mut sparse = read_object_for_write(&path)?;
        if let Some(full) = full.as_object() {
            for (key, value) in full {
                sparse.remove(key);
                if !LAUNCHER_PREFERENCES.contains(&key.as_str()) && base.get(key) != Some(value) {
                    sparse.insert(key.clone(), value.clone());
                }
            }
        }
        let binding = crate::instances::read_binding(dir);
        let version = if binding.version.is_empty() {
            &self.version
        } else {
            &binding.version
        };
        sparse.insert("version".into(), serde_json::json!(version));
        sparse.insert("instance".into(), serde_json::json!(dir));
        write_json_atomic(&path, &serde_json::Value::Object(sparse))?;
        Ok(path)
    }

    /// Launch overrides, excluding identity and launcher-wide preferences.
    pub fn profile_keys(dir: &Path) -> Vec<String> {
        read_json(&dir.join(Self::PROFILE))
            .and_then(|v| v.as_object().cloned())
            .map(|map| {
                map.into_iter()
                    .map(|(key, _)| key)
                    .filter(|key| {
                        key != "instance"
                            && key != "version"
                            && !LAUNCHER_PREFERENCES.contains(&key.as_str())
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Change selection without copying any merged profile values to globals.
    pub fn set_current_instance(dir: &Path) -> Result<(), String> {
        let selection = (!dir.as_os_str().is_empty()).then_some(dir);
        Self::set_selection_in(&Self::file(), selection)
    }

    /// Select the base/default profile, preserving every machine-level setting.
    pub fn clear_current_instance() -> Result<(), String> {
        Self::set_selection_in(&Self::file(), None)
    }

    fn set_selection_in(path: &Path, selection: Option<&Path>) -> Result<(), String> {
        let _guard = CONFIG_WRITE_LOCK
            .lock()
            .map_err(|_| "settings write lock is unavailable".to_string())?;
        let mut map = read_object_for_write(path)?;
        map.insert("instance".into(), serde_json::json!(selection));
        write_json_atomic(path, &serde_json::Value::Object(map))
    }

    /// Safe to call on a merged profile: only launcher preferences are written.
    pub fn save_launcher_preferences(&self) -> Result<PathBuf, String> {
        self.save_launcher_preferences_to(&Self::file())
    }

    fn save_launcher_preferences_to(&self, path: &Path) -> Result<PathBuf, String> {
        self.validate_launcher_preferences()?;
        let _guard = CONFIG_WRITE_LOCK
            .lock()
            .map_err(|_| "settings write lock is unavailable".to_string())?;
        let mut map = read_object_for_write(path)?;
        // 0.2.1: alts are an in-game preference (saturn.txt). Drop a stale key
        // written by older launchers so it never comes back on a later save.
        map.remove("alts");
        let full = serde_json::to_value(self).map_err(|e| e.to_string())?;
        for key in LAUNCHER_PREFERENCES {
            map.insert((*key).into(), full[*key].clone());
        }
        write_json_atomic(path, &serde_json::Value::Object(map))?;
        Ok(path.to_path_buf())
    }

    /// Auto-setup changes only shared runtime paths, never a merged profile's
    /// identity, engine selection, game folder, or other machine preferences.
    pub fn save_native_paths(client: &Path, resources: &Path) -> Result<(), String> {
        Self::save_native_paths_to(&Self::file(), client, resources)
    }

    fn save_native_paths_to(path: &Path, client: &Path, resources: &Path) -> Result<(), String> {
        let _guard = CONFIG_WRITE_LOCK
            .lock()
            .map_err(|_| "settings write lock is unavailable".to_string())?;
        let mut map = read_object_for_write(path)?;
        map.insert("client".into(), serde_json::json!(client));
        map.insert("resources".into(), serde_json::json!(resources));
        map.insert(
            "runtime".into(),
            serde_json::json!(crate::native_setup::bundle_id()),
        );
        write_json_atomic(path, &serde_json::Value::Object(map))
    }

    /// Save machine defaults. Call only on Config::load(), not a merged profile;
    /// profile editors use save_profile_for and UI editors use the method above.
    pub fn save(&self) -> Result<PathBuf, String> {
        self.validate_launch_preferences()?;
        self.validate_launcher_preferences()?;
        let path = Self::file();
        let _guard = CONFIG_WRITE_LOCK
            .lock()
            .map_err(|_| "settings write lock is unavailable".to_string())?;
        let mut map = read_object_for_write(&path)?;
        map.remove("alts");
        if let serde_json::Value::Object(full) =
            serde_json::to_value(self).map_err(|e| e.to_string())?
        {
            map.extend(full);
        }
        write_json_atomic(&path, &serde_json::Value::Object(map))?;
        Ok(path)
    }

    fn validate_launch_preferences(&self) -> Result<(), String> {
        validate_renderer(&self.renderer)?;
        if let Some(path) = &self.java_path {
            if path.as_os_str().is_empty() || path.to_string_lossy().chars().any(char::is_control) {
                return Err(
                    "Java executable must be a nonempty path without control characters".into(),
                );
            }
        }
        Ok(())
    }

    fn validate_launcher_preferences(&self) -> Result<(), String> {
        if !(85..=125).contains(&self.interface_scale) {
            return Err("interface scale must be 85..=125 percent".into());
        }
        validate_download_workers(self.download_workers)?;
        validate_discord_invite(&self.discord_invite)
    }

    /// The token the game is handed. A stable per-player value, not the literal
    /// "0": some server plugins reject an obviously empty session.
    pub fn token(&self) -> String {
        if !self.access_token.is_empty() {
            return self.access_token.clone();
        }
        if self.offline {
            auth::offline_uuid_undashed(&self.username)
        } else {
            "0".into()
        }
    }

    pub fn user_type(&self) -> String {
        if self.offline { "legacy" } else { "msa" }.to_string()
    }

    /// Native paths that were never configured, looked for beside the usual
    /// source-tree layout. Returns nothing it cannot find.
    pub fn detect_native(&mut self, root: &Path) -> Vec<String> {
        let mut found = Vec::new();
        // The vendored engine sits beside the launcher's own workspace root.
        let engine = root.join("saturn");

        if self.client.is_none() {
            for profile in ["release", "fast", "debug"] {
                let exe = engine.join("target").join(profile).join(if cfg!(windows) {
                    "saturn-client.exe"
                } else {
                    "saturn-client"
                });
                if exe.is_file() {
                    self.client = Some(exe.clone());
                    found.push(format!("client {}", exe.display()));
                    break;
                }
            }
        }
        if self.resources.is_none() {
            let prepared = engine.join(".local");
            if let Ok(entries) = std::fs::read_dir(&prepared) {
                let mut dirs: Vec<PathBuf> = entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.is_dir()
                            && p.file_name()
                                .map(|n| n.to_string_lossy().starts_with("prepared"))
                                .unwrap_or(false)
                    })
                    .collect();
                dirs.sort();
                if let Some(p) = dirs.pop() {
                    self.resources = Some(p.clone());
                    found.push(format!("resources {}", p.display()));
                }
            }
        }
        if self.instance.is_none() {
            // Instances belong to the launcher, not to wherever the engine was
            // built, so they live beside the config rather than under it. The
            // version is the bucket, the profile its own folder inside it:
            // every profile keeps its worlds, mods and packs apart.
            let instance = crate::config_dir()
                .join("instances")
                .join(if self.version.is_empty() {
                    "default".to_owned()
                } else {
                    self.version.clone()
                })
                .join(if self.engine == Engine::Native {
                    "default-saturn"
                } else {
                    "default"
                });
            self.instance = Some(instance.clone());
            found.push(format!(
                "instance {} (created on launch)",
                instance.display()
            ));
        }
        found
    }

    /// Turn `Auto` into an engine that can actually start, filling in native
    /// paths found beside the executable so nothing has to be configured by
    /// hand. Shared by the CLI and the windowed launcher.
    pub fn resolve_engine(&mut self) -> Engine {
        if self.engine != Engine::Auto {
            return self.engine;
        }
        let mut roots: Vec<PathBuf> = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                roots.push(dir.to_path_buf());
                if let Some(parent) = dir.parent() {
                    roots.push(parent.to_path_buf());
                }
            }
        }
        roots.push(std::env::current_dir().unwrap_or_default());
        for root in &roots {
            self.detect_native(root);
            if self.client.is_some() && self.resources.is_some() {
                return Engine::Native;
            }
        }
        Engine::Java
    }

    /// The plan for the native engine, validated enough to explain what is
    /// missing when it is not there.
    pub fn engine_plan(&self, mc: &crate::MinecraftDir) -> Result<crate::EnginePlan, String> {
        use crate::native::{EnginePlan, Session};
        let client = self
            .client
            .clone()
            .ok_or("no native engine binary. Set: saturn config set client <path>")?;
        let resources = self
            .resources
            .clone()
            .ok_or("no prepared engine files. Set: saturn config set resources <path>")?;
        if !client.is_file() {
            return Err(format!("no engine binary at {}", client.display()));
        }
        if !resources.is_dir() {
            return Err(format!(
                "no prepared resources at {}; run saturn-prepare first",
                resources.display()
            ));
        }
        let game_dir = self.instance.clone().unwrap_or_else(|| mc.root.clone());
        Ok(EnginePlan {
            client,
            resources,
            home: game_dir.join("saturn"),
            game_dir,
            width: self.width,
            height: self.height,
            fullscreen: self.fullscreen,
            server: self.server.clone(),
            world: self.world.clone(),
            extra_args: self.engine_args.clone(),
            discord_presence: self.discord_presence,
            session: Session::offline(
                &self.username,
                &crate::auth::offline_uuid_undashed(&self.username),
                &self.token(),
            ),
        })
    }

    /// The Java launch plan. `game_dir` is the *instance*, not the store and not
    /// `.minecraft`: the JVM writes `options.txt`, `logs/`, `saves/` and
    /// screenshots straight into whatever it is given, so pointing it at the
    /// store root would dissolve a profile's data into the launcher's own
    /// folders and make every instance share one set of worlds.
    pub fn launch_profile(
        &self,
        mc: &crate::MinecraftDir,
        resolved: &crate::ResolvedVersion,
    ) -> crate::LaunchProfile {
        let game_dir = self.instance.clone().unwrap_or_else(|| mc.root.clone());
        crate::LaunchProfile {
            username: self.username.clone(),
            version_id: self.version.clone(),
            natives_dir: game_dir.join("natives"),
            game_dir,
            assets_dir: mc.assets_dir(),
            asset_index: resolved.asset_index_id.clone(),
            classpath: resolved.classpath.clone(),
            server: self.server.clone(),
            memory_mb: self.memory_mb,
            width: self.width,
            height: self.height,
            demo: false,
            user_type: self.user_type(),
            access_token: self.token(),
            extra_jvm_args: self.jvm_args.clone(),
        }
    }

    /// `config set <key> <value>` — one flat namespace of keys, no nesting.
    pub fn set(&mut self, key: &str, value: &str) -> Result<String, String> {
        let listed = |csv: &str| {
            csv.split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let number = |text: &str| {
            text.trim()
                .parse::<u32>()
                .map_err(|_| format!("{text} is not a number"))
        };
        // An empty value clears the setting, so `config set client ""` puts the
        // auto-detection back in charge instead of storing a blank path.
        let opt_path = |text: &str| {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(PathBuf::from(trimmed))
            }
        };
        let shown = |p: &Option<PathBuf>| {
            p.as_ref()
                .map(|v| v.display().to_string())
                .unwrap_or_else(|| "<auto>".into())
        };

        match key {
            "username" => {
                auth::validate_username(value.trim())?;
                self.username = value.trim().to_string();
                Ok(self.username.clone())
            }
            "offline" => {
                self.offline = parse_bool(value)?;
                Ok(self.offline.to_string())
            }
            "token" => {
                self.access_token = value.trim().to_string();
                Ok(if self.access_token.is_empty() {
                    "<derived>".into()
                } else {
                    "set".into()
                })
            }
            "engine" => {
                self.engine = Engine::parse(value.trim())
                    .ok_or_else(|| format!("engine is auto, java or native, not {value}"))?;
                Ok(self.engine.label().to_string())
            }
            "version" => {
                self.version = value.trim().to_string();
                Ok(self.version.clone())
            }
            "server" => {
                self.server = if value.trim().is_empty() {
                    None
                } else {
                    Some(value.trim().to_string())
                };
                Ok(self.server.clone().unwrap_or_else(|| "<cleared>".into()))
            }
            "world" => {
                self.world = if value.trim().is_empty() {
                    None
                } else {
                    Some(value.trim().to_string())
                };
                Ok(self.world.clone().unwrap_or_else(|| "<cleared>".into()))
            }
            "memory" => {
                self.memory_mb = number(value)?;
                Ok(self.memory_mb.to_string())
            }
            "width" => {
                self.width = number(value)?;
                Ok(self.width.to_string())
            }
            "height" => {
                self.height = number(value)?;
                Ok(self.height.to_string())
            }
            "fullscreen" => {
                self.fullscreen = parse_bool(value)?;
                Ok(self.fullscreen.to_string())
            }
            "gamedir" => {
                self.game_dir = opt_path(value);
                Ok(shown(&self.game_dir))
            }
            "client" => {
                self.client = opt_path(value);
                Ok(shown(&self.client))
            }
            "resources" => {
                self.resources = opt_path(value);
                Ok(shown(&self.resources))
            }
            "instance" => {
                self.instance = opt_path(value);
                Ok(shown(&self.instance))
            }
            "javapath" => {
                if value.chars().any(char::is_control) {
                    return Err("Java executable path cannot contain control characters".into());
                }
                self.java_path = opt_path(value);
                Ok(shown(&self.java_path))
            }
            "renderer" => {
                let renderer = value.trim().to_ascii_lowercase();
                validate_renderer(&renderer)?;
                self.renderer = renderer;
                Ok(self.renderer.clone())
            }
            "jvmargs" => {
                self.jvm_args = listed(value);
                Ok(format!("{} args", self.jvm_args.len()))
            }
            "engineargs" => {
                self.engine_args = listed(value);
                Ok(format!("{} args", self.engine_args.len()))
            }
            "reducedmotion" => {
                self.reduced_motion = parse_bool(value)?;
                Ok(self.reduced_motion.to_string())
            }
            "interfacescale" => {
                let scale = number(value)?;
                if !(85..=125).contains(&scale) {
                    return Err("interface scale must be 85..=125 percent".into());
                }
                self.interface_scale = scale;
                Ok(scale.to_string())
            }
            "compactsidebar" => {
                self.compact_sidebar = parse_bool(value)?;
                Ok(self.compact_sidebar.to_string())
            }
            "hidewhileplaying" => {
                self.hide_while_playing = parse_bool(value)?;
                Ok(self.hide_while_playing.to_string())
            }
            "ambientmotion" => {
                self.ambient_motion = parse_bool(value)?;
                Ok(self.ambient_motion.to_string())
            }
            "discordinvite" => {
                let invite = value.trim();
                validate_discord_invite(invite)?;
                self.discord_invite = invite.to_string();
                Ok(self.discord_invite.clone())
            }
            "discordpresence" => {
                self.discord_presence = parse_bool(value)?;
                Ok(self.discord_presence.to_string())
            }
            "discordappid" => {
                let id = value.trim();
                if !id.is_empty() && !id.bytes().all(|b| b.is_ascii_digit()) {
                    return Err("Discord application id must be digits (or blank for the built-in)".into());
                }
                self.discord_app_id = id.to_string();
                Ok(self.discord_app_id.clone())
            }
            "downloadworkers" => {
                let workers = number(value)?;
                validate_download_workers(workers)?;
                self.download_workers = workers;
                Ok(workers.to_string())
            }
            other => Err(format!(
                "unknown setting {other} (try: {})",
                KEYS.join(", ")
            )),
        }
    }
}

const KEYS: &[&str] = &[
    "username",
    "offline",
    "token",
    "engine",
    "version",
    "server",
    "world",
    "memory",
    "width",
    "height",
    "fullscreen",
    "gamedir",
    "client",
    "resources",
    "instance",
    "javapath",
    "jvmargs",
    "engineargs",
    "renderer",
    "reducedmotion",
    "interfacescale",
    "compactsidebar",
    "hidewhileplaying",
    "ambientmotion",
    "discordinvite",
    "discordpresence",
    "discordappid",
    "downloadworkers",
];

const LAUNCHER_PREFERENCES: &[&str] = &[
    "reducedMotion",
    "interfaceScale",
    "compactSidebar",
    "hideWhilePlaying",
    "ambientMotion",
    "discordInvite",
    "discordPresence",
    "discordAppId",
    "downloadWorkers",
    // Machine state, not a profile choice: a profile must not pin the client
    // from before a launcher update.
    "runtime",
];

static CONFIG_WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static WRITE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn validate_renderer(value: &str) -> Result<(), String> {
    match value {
        "auto" | "vulkan" | "gl" | "dx12" => Ok(()),
        _ => Err("renderer must be auto, vulkan, gl or dx12 (native engine only)".into()),
    }
}

fn validate_download_workers(workers: u32) -> Result<(), String> {
    if (1..=16).contains(&workers) {
        Ok(())
    } else {
        Err("download workers must be 1..=16".into())
    }
}

fn validate_discord_invite(value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Ok(());
    }
    let valid = reqwest::Url::parse(value).ok().is_some_and(|url| {
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || value
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
        {
            return false;
        }
        let code = match url.host_str() {
            Some("discord.gg") => url.path().strip_prefix('/'),
            Some("discord.com" | "www.discord.com" | "discordapp.com" | "www.discordapp.com") => {
                url.path().strip_prefix("/invite/")
            }
            _ => None,
        };
        code.is_some_and(|code| {
            !code.is_empty()
                && code.len() <= 128
                && code
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
    });
    if valid {
        Ok(())
    } else {
        Err("Discord invite must be empty or an HTTPS discord.gg/code or discord.com/invite/code URL".into())
    }
}

fn parse_bool(value: &str) -> Result<bool, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        other => Err(format!("not a yes/no value: {other}")),
    }
}

/// A JSON file as a value, or `None` when it is missing or malformed. A profile
/// that cannot be read must not stop a launch: the global settings still work.
fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

fn read_json(path: &Path) -> Option<serde_json::Value> {
    crate::instances::reject_links(path).ok()?;
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(strip_bom(&text)).ok()
}

pub(crate) fn read_object_for_write(
    path: &Path,
) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    crate::instances::reject_links(path)?;
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(serde_json::Map::new());
        }
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let value: serde_json::Value =
        serde_json::from_str(strip_bom(&text)).map_err(|e| format!("{}: {e}", path.display()))?;
    match value {
        serde_json::Value::Object(map) => Ok(map),
        _ => Err(format!("{} is not a JSON object", path.display())),
    }
}

pub(crate) fn write_json_atomic(path: &Path, value: &serde_json::Value) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    write_bytes_atomic(path, &bytes)
}

pub(crate) fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    crate::instances::reject_links(path)?;
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if !meta.is_file() {
            return Err(format!("{} is not a regular settings file", path.display()));
        }
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    crate::instances::reject_links(parent)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let id = WRITE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temp = parent.join(format!(
        ".saturn-write-{}-{stamp}-{id}.tmp",
        std::process::id()
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|e| format!("{}: {e}", temp.display()))?;
    let written = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    if let Err(error) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("{}: {error}", temp.display()));
    }
    if let Err(error) = crate::instances::reject_links(path) {
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }
    if let Err(error) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("{}: {error}", path.display()));
    }
    Ok(())
}

/// `base` with `patch`'s top-level keys laid over it. Only objects merge;
/// anything else is taken whole, because a settings file that is not an object
/// is not a settings file.
fn overlay(base: &serde_json::Value, patch: &serde_json::Value) -> serde_json::Value {
    let (Some(base), Some(patch)) = (base.as_object(), patch.as_object()) else {
        return patch.clone();
    };
    let mut out = base.clone();
    for (key, value) in patch {
        out.insert(key.clone(), value.clone());
    }
    serde_json::Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_utf8_bom_is_not_a_broken_config() {
        assert_eq!(strip_bom("\u{feff}{\"version\":\"26.3\"}"), "{\"version\":\"26.3\"}");
        assert_eq!(strip_bom("{\"version\":\"26.3\"}"), "{\"version\":\"26.3\"}");
    }

    #[test]
    fn offline_identity_is_stable() {
        let mut cfg = Config::default();
        cfg.username = "player".into();
        // Derived, not the literal "0": plugins that sniff the session reject it.
        assert_eq!(cfg.token(), "b103320172923cac9bf02059ac139adc");
        assert_eq!(cfg.user_type(), "legacy");

        cfg.offline = false;
        assert_eq!(cfg.user_type(), "msa");
        cfg.access_token = "realtoken".into();
        assert_eq!(cfg.token(), "realtoken");
    }

    #[test]
    fn an_empty_path_clears_the_setting() {
        // Storing "" instead of None is what made auto-detection stop working.
        let mut cfg = Config::default();
        cfg.set("client", "C:/somewhere/saturn-client.exe").unwrap();
        assert!(cfg.client.is_some());
        cfg.set("client", "").unwrap();
        assert!(cfg.client.is_none());
    }

    #[test]
    fn setters_validate() {
        let mut cfg = Config::default();
        assert!(cfg.set("username", "no spaces allowed").is_err());
        assert!(cfg.set("memory", "banana").is_err());
        assert!(cfg.set("engine", "quilt").is_err());
        assert!(cfg.set("nonsense", "x").is_err());
        assert_eq!(cfg.set("engine", "Native").unwrap(), "native");
        assert_eq!(cfg.set("offline", "off").unwrap(), "false");
        assert_eq!(
            cfg.set("jvmargs", "-XX:+UseZGC, -XX:+AlwaysPreTouch")
                .unwrap(),
            "2 args"
        );
        assert_eq!(cfg.jvm_args[1], "-XX:+AlwaysPreTouch");
    }

    #[test]
    fn detect_leaves_paths_it_cannot_find_unset() {
        let mut cfg = Config::default();
        cfg.version = "26.3".into();
        cfg.detect_native(Path::new("C:/definitely/not/here"));
        assert!(cfg.client.is_none());
        assert!(cfg.resources.is_none());
        // Instances belong to the launcher, so this one is always resolvable.
        let instance = cfg.instance.unwrap();
        assert!(instance.parent().unwrap().ends_with("26.3"));
    }

    #[test]
    fn round_trips_through_json() {
        let mut cfg = Config::default();
        cfg.username = "Waffy".into();
        cfg.server = Some("127.0.0.1:25565".into());
        cfg.jvm_args = vec!["-XX:+UseZGC".into()];
        cfg.reduced_motion = false;
        cfg.interface_scale = 115;
        cfg.compact_sidebar = true;
        cfg.java_path = Some(PathBuf::from("custom-java"));
        cfg.renderer = "vulkan".into();
        cfg.hide_while_playing = false;
        cfg.ambient_motion = true;
        cfg.download_workers = 8;
        let text = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&text).unwrap();
        assert_eq!(back.username, "Waffy");
        assert_eq!(back.server.unwrap(), "127.0.0.1:25565");
        assert_eq!(back.jvm_args, vec!["-XX:+UseZGC"]);
        assert!(back.offline);
        assert!(!back.reduced_motion);
        assert_eq!(back.interface_scale, 115);
        assert!(back.compact_sidebar);
        assert_eq!(back.java_path, Some(PathBuf::from("custom-java")));
        assert_eq!(back.renderer, "vulkan");
        assert!(!back.hide_while_playing);
        assert!(back.ambient_motion);
        assert_eq!(back.download_workers, 8);
        // A file written by an older build still loads.
        let partial: Config = serde_json::from_str(r#"{"username":"Notch"}"#).unwrap();
        assert_eq!(partial.username, "Notch");
        assert_eq!(partial.memory_mb, 4096);
        assert!(!partial.reduced_motion);
        assert_eq!(partial.interface_scale, 100);
        assert!(!partial.compact_sidebar);
        assert_eq!(partial.java_path, None);
        assert_eq!(partial.renderer, "auto");
        assert!(partial.hide_while_playing);
        assert!(!partial.ambient_motion);
        assert_eq!(partial.download_workers, 4);
        assert_eq!(partial.discord_invite, Config::default().discord_invite);
        assert!(partial.discord_app_id.is_empty());
        assert_eq!(Config::default().username, "Player");
    }

    #[test]
    fn launcher_preferences_validate() {
        let mut cfg = Config::default();
        assert!(cfg.set("interfacescale", "84").is_err());
        assert!(cfg.set("interfacescale", "126").is_err());
        assert_eq!(cfg.set("interfacescale", "125").unwrap(), "125");
        assert_eq!(cfg.set("reducedmotion", "off").unwrap(), "false");
        assert_eq!(cfg.set("compactsidebar", "on").unwrap(), "true");
        assert_eq!(cfg.set("hidewhileplaying", "off").unwrap(), "false");
        assert_eq!(cfg.set("ambientmotion", "on").unwrap(), "true");
        assert!(cfg.set("downloadworkers", "0").is_err());
        assert!(cfg.set("downloadworkers", "17").is_err());
        assert_eq!(cfg.set("downloadworkers", "8").unwrap(), "8");
        assert_eq!(cfg.set("renderer", "Vulkan").unwrap(), "vulkan");
        assert!(cfg.set("renderer", "opengl-or-anything").is_err());
        assert_eq!(cfg.renderer, "vulkan");
        assert!(cfg.set("javapath", "java\nexe").is_err());
        cfg.set("javapath", "custom-java").unwrap();
        assert_eq!(cfg.java_path.as_deref(), Some(Path::new("custom-java")));
        cfg.set("javapath", " ").unwrap();
        assert_eq!(cfg.java_path, None);
        assert!(cfg.set("discordinvite", "javascript:alert(1)").is_err());
        assert!(
            cfg.set("discordinvite", "https://discord.gg.evil.invalid/code")
                .is_err()
        );
        assert!(
            cfg.set("discordinvite", "https://discord.gg@evil.invalid/code")
                .is_err()
        );
        assert!(
            cfg.set("discordinvite", "https://discord.gg/test-code")
                .is_ok()
        );
        assert!(cfg.set("discordinvite", "").is_ok());
    }

    #[test]
    fn detects_the_vendored_saturn_layout() {
        let root = std::env::temp_dir().join(format!("saturn-detect-{}", std::process::id()));
        let engine = root.join("saturn");
        let binary = engine.join("target/release").join(if cfg!(windows) {
            "saturn-client.exe"
        } else {
            "saturn-client"
        });
        let resources = engine.join(".local/prepared-test");
        std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&resources).unwrap();
        std::fs::write(&binary, []).unwrap();
        let mut cfg = Config::default();
        cfg.detect_native(&root);
        assert_eq!(cfg.client.as_ref(), Some(&binary));
        assert_eq!(cfg.resources.as_ref(), Some(&resources));
        let explicit = root.join("configured-client");
        cfg.client = Some(explicit.clone());
        cfg.detect_native(&root);
        assert_eq!(cfg.client, Some(explicit));
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let id = WRITE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "saturn-profile-{tag}-{}-{stamp}-{id}",
            std::process::id()
        ));
        std::fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn a_profile_overrides_only_what_it_names() {
        let dir = temp_dir("merge");
        let global = dir.join("global.json");
        write_json_atomic(
            &global,
            &serde_json::json!({"username":"Waffy","memoryMb":4096,"offline":true}),
        )
        .unwrap();
        write_json_atomic(
            &dir.join(Config::PROFILE),
            &serde_json::json!({"username":"Notch","memoryMb":8192}),
        )
        .unwrap();
        let cfg = Config::for_instance_from(&dir, &global);
        assert_eq!(cfg.username, "Notch");
        assert_eq!(cfg.memory_mb, 8192);
        assert!(cfg.offline);
        assert_eq!(cfg.instance.as_deref(), Some(dir.as_path()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saving_a_profile_is_sparse_even_with_missing_global_keys() {
        let dir = temp_dir("sparse");
        let global = dir.join("global.json");
        write_json_atomic(&global, &serde_json::json!({"username":"Player"})).unwrap();
        let mut cfg = Config::load_from(&global);
        cfg.username = "Second".into();
        cfg.memory_mb = 5120;
        cfg.ambient_motion = true;
        cfg.download_workers = 8;
        cfg.instance = Some(dir.join("stale"));
        let path = cfg.save_profile_with_base(&dir, &global).unwrap();
        let written = read_json(&path).unwrap();
        let keys = written.as_object().unwrap();
        assert_eq!(keys["username"], "Second");
        assert_eq!(keys["memoryMb"], 5120);
        assert_eq!(keys["instance"], serde_json::json!(dir));
        assert!(!keys.contains_key("fullscreen"));
        assert!(!keys.contains_key("ambientMotion"));
        assert!(!keys.contains_key("downloadWorkers"));
        assert_eq!(Config::profile_keys(&dir), vec!["memoryMb", "username"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_broken_profile_uses_fixture_globals_not_another_profile() {
        let dir = temp_dir("broken");
        let global = dir.join("global.json");
        write_json_atomic(
            &global,
            &serde_json::json!({"username":"SavedName","instance":"other-profile"}),
        )
        .unwrap();
        for broken in ["{ this is not json", "[]", r#"{"memoryMb":"bad"}"#] {
            std::fs::write(dir.join(Config::PROFILE), broken).unwrap();
            let cfg = Config::for_instance_from(&dir, &global);
            assert_eq!(cfg.username, "SavedName");
            assert_eq!(cfg.instance.as_deref(), Some(dir.as_path()));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn binding_version_and_selected_path_are_authoritative() {
        let dir = temp_dir("binding");
        let global = dir.join("global.json");
        write_json_atomic(
            &global,
            &serde_json::json!({"version":"global","instance":"other","memoryMb":3072}),
        )
        .unwrap();
        write_json_atomic(
            &dir.join(Config::PROFILE),
            &serde_json::json!({"version":"stale","instance":"old","memoryMb":6144}),
        )
        .unwrap();
        crate::instances::write_binding(
            &dir,
            &crate::instances::Binding {
                name: "profile".into(),
                version: "1.21.1".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let mut cfg = Config::for_instance_from(&dir, &global);
        assert_eq!(cfg.version, "1.21.1");
        assert_eq!(cfg.instance.as_deref(), Some(dir.as_path()));
        assert_eq!(cfg.memory_mb, 6144);
        cfg.version = "accidentally-changed".into();
        cfg.save_profile_with_base(&dir, &global).unwrap();
        assert_eq!(
            read_json(&dir.join(Config::PROFILE)).unwrap()["version"],
            "1.21.1"
        );
        crate::instances::write_binding(
            &dir,
            &crate::instances::Binding {
                name: "profile".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(Config::for_instance_from(&dir, &global).version, "1.21.1");
        let base = Config::for_instance_from(Path::new(""), &global);
        assert_eq!(base.instance, None);
        assert_eq!(base.version, "global");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn launcher_preferences_never_leak_profile_values_into_globals() {
        let dir = temp_dir("preferences");
        let global = dir.join("global.json");
        let before = serde_json::json!({
            "username":"SavedName", "version":"1.20.4", "memoryMb":3072,
            "instance":"selected", "javaPath":"base-java", "renderer":"auto",
            "unknownFutureSetting":{"keep":true}, "reducedMotion":true
        });
        write_json_atomic(&global, &before).unwrap();
        write_json_atomic(
            &dir.join(Config::PROFILE),
            &serde_json::json!({
                "username":"ProfileName", "version":"1.21.1", "memoryMb":8192,
                "javaPath":"profile-java", "renderer":"vulkan", "reducedMotion":false,
                "downloadWorkers":16, "ambientMotion":true
            }),
        )
        .unwrap();
        let mut cfg = Config::for_instance_from(&dir, &global);
        assert!(cfg.reduced_motion);
        assert!(!cfg.ambient_motion);
        assert_eq!(cfg.download_workers, 4);
        cfg.hide_while_playing = false;
        cfg.ambient_motion = true;
        cfg.download_workers = 8;
        cfg.save_launcher_preferences_to(&global).unwrap();
        let after = read_json(&global).unwrap();
        for key in [
            "username",
            "version",
            "memoryMb",
            "instance",
            "javaPath",
            "renderer",
            "unknownFutureSetting",
        ] {
            assert_eq!(after[key], before[key], "profile contaminated global {key}");
        }
        assert_eq!(after["hideWhilePlaying"], false);
        assert_eq!(after["ambientMotion"], true);
        assert_eq!(after["downloadWorkers"], 8);
        cfg.save_profile_with_base(&dir, &global).unwrap();
        let patch = read_json(&dir.join(Config::PROFILE)).unwrap();
        for key in LAUNCHER_PREFERENCES {
            assert!(patch.get(*key).is_none());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn selection_and_clear_touch_only_the_selection_key() {
        let dir = temp_dir("selection");
        let global = dir.join("global.json");
        let before = serde_json::json!({"username":"SavedName","version":"base","memoryMb":3072,"unknown":42});
        write_json_atomic(&global, &before).unwrap();
        Config::set_selection_in(&global, Some(&dir)).unwrap();
        assert_eq!(
            Config::load_from(&global).instance.as_deref(),
            Some(dir.as_path())
        );
        Config::set_selection_in(&global, None).unwrap();
        let after = read_json(&global).unwrap();
        assert!(after["instance"].is_null());
        for (key, value) in before.as_object().unwrap() {
            assert_eq!(&after[key], value);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn native_setup_saves_paths_without_changing_profile_or_identity() {
        let dir = temp_dir("native-setup");
        let global = dir.join("global.json");
        let before = serde_json::json!({"username":"KeepName", "instance":"keep-worlds",
            "version":"1.21.1", "engine":"java", "memoryMb":8192, "futureSetting":42});
        write_json_atomic(&global, &before).unwrap();
        Config::save_native_paths_to(&global, &dir.join("client"), &dir.join("resources")).unwrap();
        let after = read_json(&global).unwrap();
        for (key, value) in before.as_object().unwrap() { assert_eq!(&after[key], value); }
        assert_eq!(after["client"], serde_json::json!(dir.join("client")));
        assert_eq!(after["resources"], serde_json::json!(dir.join("resources")));
        assert_eq!(
            after["runtime"],
            serde_json::json!(crate::native_setup::bundle_id())
        );
        std::fs::write(&global, b"broken").unwrap();
        assert!(Config::save_native_paths_to(&global, &dir.join("client"), &dir.join("resources")).is_err());
        assert_eq!(std::fs::read(&global).unwrap(), b"broken");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_existing_json_is_not_overwritten_by_partial_saves() {
        let dir = temp_dir("invalid-global");
        let global = dir.join("global.json");
        for broken in ["not json", "[]"] {
            std::fs::write(&global, broken).unwrap();
            assert!(
                Config::default()
                    .save_launcher_preferences_to(&global)
                    .is_err()
            );
            assert!(Config::set_selection_in(&global, None).is_err());
            assert_eq!(std::fs::read_to_string(&global).unwrap(), broken);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

//! `server.properties` — an ordered key/value file with no quoting, no
//! escaping, and no mercy for reordered keys. Minecraft rewrites it on every
//! clean shutdown, but between writes it is the only place the truth lives, so
//! unknown keys are preserved verbatim and comments are dropped the way the
//! server itself drops them.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct Properties {
    entries: Vec<(String, String)>,
}

/// Everything the settings page edits, in the order it presents them. Keeping
/// the list here means the UI never invents a key name.
pub const KNOWN: &[(&str, &str)] = &[
    ("motd", "Message of the day"),
    ("max-players", "Max players"),
    ("online-mode", "Verify accounts"),
    ("white-list", "Whitelist only"),
    ("view-distance", "View distance"),
    ("simulation-distance", "Simulation distance"),
    ("difficulty", "Difficulty"),
    ("gamemode", "Default gamemode"),
    ("pvp", "Player vs player"),
    ("hardcore", "Hardcore"),
    ("allow-flight", "Allow flight"),
    ("allow-nether", "Allow nether"),
    ("enable-command-block", "Command blocks"),
    ("spawn-protection", "Spawn protection"),
    ("level-name", "World folder"),
    ("level-seed", "Seed"),
    ("server-port", "Port"),
    ("enforce-secure-profile", "Enforce secure profile"),
    ("network-compression-threshold", "Compression threshold"),
    ("max-tick-time", "Max tick time (ms)"),
    ("player-idle-timeout", "Idle timeout (min)"),
    ("require-resource-pack", "Require resource pack"),
    ("resource-pack", "Resource pack URL"),
];

impl Properties {
    pub fn parse(text: &str) -> Self {
        let mut entries = Vec::new();
        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            let trimmed = line.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            if key.is_empty() {
                continue;
            }
            entries.push((key.to_string(), value.to_string()));
        }
        Self { entries }
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    pub fn render(&self) -> String {
        let mut out = String::new();
        for (key, value) in &self.entries {
            out.push_str(key);
            out.push('=');
            out.push_str(value);
            out.push('\n');
        }
        out
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
        }
        std::fs::write(path, self.render())
            .map_err(|e| format!("could not write {}: {e}", path.display()))
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// Set a key, keeping its position. An absent key is appended so a fresh
    /// file grows in the order the server expects.
    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        if let Some(slot) = self.entries.iter_mut().find(|(k, _)| k == key) {
            slot.1 = value;
            return;
        }
        self.entries.push((key.to_string(), value));
    }

    pub fn bool_of(&self, key: &str, fallback: bool) -> bool {
        match self.get(key).map(str::trim) {
            Some("true") | Some("TRUE") | Some("True") => true,
            Some("false") | Some("FALSE") | Some("False") => false,
            _ => fallback,
        }
    }

    pub fn number_of(&self, key: &str, fallback: i64) -> i64 {
        self.get(key)
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(fallback)
    }

    pub fn set_bool(&mut self, key: &str, value: bool) {
        self.set(key, if value { "true" } else { "false" });
    }

    pub fn set_number(&mut self, key: &str, value: i64) {
        self.set(key, value.to_string());
    }

    /// `server.properties` for a brand-new world, with the launcher's defaults
    /// applied on top of the server's own.
    pub fn fresh(port: u16) -> Self {
        let mut props = Self::default();
        for (key, value) in [
            ("enable-command-block", "true"),
            ("gamemode", "survival"),
            ("generate-structures", "true"),
            ("difficulty", "normal"),
            ("spawn-monsters", "true"),
            ("pvp", "true"),
            ("level-name", "world"),
            ("motd", "Hosted from Saturn"),
            ("max-players", "20"),
            ("online-mode", "true"),
            ("view-distance", "10"),
            ("simulation-distance", "10"),
            ("white-list", "false"),
            ("allow-flight", "false"),
            ("spawn-protection", "16"),
            ("enforce-secure-profile", "true"),
            ("network-compression-threshold", "256"),
            ("max-tick-time", "60000"),
            ("sync-chunk-writes", "true"),
            ("prevent-proxy-connections", "false"),
            ("enable-status", "true"),
        ] {
            props.set(key, value);
        }
        props.set_number("server-port", port as i64);
        props
    }

    /// Check whether RCON is active and using an empty or default/weak password.
    pub fn is_rcon_insecure(&self) -> bool {
        if !self.bool_of("enable-rcon", false) {
            return false;
        }
        let pass = self.get("rcon.password").unwrap_or("").trim();
        pass.is_empty() || pass == "minecraft" || pass == "password" || pass == "123456"
    }

    /// Check whether the server is operating in offline mode (account verification disabled).
    pub fn is_offline_mode(&self) -> bool {
        !self.bool_of("online-mode", true)
    }

    /// Check whether whitelist is strictly enforced.
    pub fn is_whitelist_enabled(&self) -> bool {
        self.bool_of("white-list", false)
    }
}

pub fn path_for(dir: &Path) -> PathBuf {
    dir.join("server.properties")
}

/// `eula.txt` is the one file a server refuses to start without, and it is a
/// plain agreement flag. Written only when the user has said yes.
pub fn write_eula(dir: &Path) -> Result<(), String> {
    let path = dir.join("eula.txt");
    std::fs::write(&path, "# Accepted through Saturn\n# https://aka.ms/MinecraftEULA\neula=true\n")
        .map_err(|e| format!("could not write {}: {e}", path.display()))
}

pub fn eula_accepted(dir: &Path) -> bool {
    Properties::load(&dir.join("eula.txt")).bool_of("eula", false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_unknown_keys() {
        let text = "# a comment\nmotd=hello world\nunknown-key=42\n\nmax-players=8\n";
        let props = Properties::parse(text);
        assert_eq!(props.get("motd"), Some("hello world"));
        assert_eq!(props.get("unknown-key"), Some("42"));
        assert_eq!(props.number_of("max-players", 0), 8);
        let rendered = props.render();
        assert!(rendered.contains("unknown-key=42"));
        assert!(!rendered.contains("a comment"));
    }

    #[test]
    fn setting_keeps_position_and_appends_new() {
        let mut props = Properties::parse("a=1\nb=2\n");
        props.set("a", "9");
        props.set("c", "3");
        assert_eq!(props.render(), "a=9\nb=2\nc=3\n");
    }

    #[test]
    fn booleans_survive_case() {
        let props = Properties::parse("online-mode=TRUE\npvp=False\n");
        assert!(props.bool_of("online-mode", false));
        assert!(!props.bool_of("pvp", true));
        assert!(props.bool_of("missing", true));
    }
}

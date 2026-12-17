//! Getting a runnable server onto disk.
//!
//! Five providers, five different shapes: Mojang ships a jar, Fabric ships a
//! launcher jar built per loader combination, Forge and NeoForge ship an
//! installer that has to be executed, and Pumpkin ships a native executable.
//! Everything is resolved at install time and verified to exist afterwards, so
//! a half-finished download never looks like a working server.

use super::{ServerKind, ServerRecord, dir_of};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

const USER_AGENT: &str = "Saturn-Launcher/0.1 (+https://github.com/Mrpopcatfrombupge/saturn-mobile-launcher)";
/// Server jars and installers come from these release and Maven hosts only.
const MAX_SERVER_BYTES: u64 = 1_500_000_000;

fn trusted_host(host: &str) -> bool {
    matches!(
        host,
        "launchermeta.mojang.com"
            | "piston-meta.mojang.com"
            | "piston-data.mojang.com"
            | "libraries.minecraft.net"
            | "resources.download.minecraft.net"
            | "meta.fabricmc.net"
            | "maven.fabricmc.net"
            | "maven.minecraftforge.net"
            | "files.minecraftforge.net"
            | "maven.neoforged.net"
            | "api.github.com"
            | "github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
    )
}

fn http() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(600))
        .connect_timeout(Duration::from_secs(30))
        .https_only(true)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5
                || attempt.url().scheme() != "https"
                || !attempt
                    .url()
                    .host_str()
                    .is_some_and(trusted_host)
            {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|e| format!("could not start an HTTP client: {e}"))
}

fn get_text(url: &str) -> Result<String, String> {
    let response = http()?
        .get(url)
        .send()
        .map_err(|e| format!("{url}: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("{url}: HTTP {}", response.status()));
    }
    response.text().map_err(|e| format!("{url}: {e}"))
}

fn get_json(url: &str) -> Result<serde_json::Value, String> {
    let text = get_text(url)?;
    serde_json::from_str(&text).map_err(|e| format!("{url}: unreadable JSON ({e})"))
}

/// Stream a URL to a file, replacing it only once the download finished. A
/// killed launcher leaves the old jar, not a truncated one.
fn download(url: &str, target: &Path, on: &mut dyn FnMut(Step)) -> Result<u64, String> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
    }
    let mut response = http()?
        .get(url)
        .send()
        .map_err(|e| format!("{url}: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("{url}: HTTP {}", response.status()));
    }
    let total = response.content_length();
    if total.is_some_and(|size| size > MAX_SERVER_BYTES) {
        return Err(format!("{url}: the server file is larger than the 1.5 GB limit."));
    }
    let temp = target.with_extension("download");
    let mut file = std::fs::File::create(&temp)
        .map_err(|e| format!("could not create {}: {e}", temp.display()))?;
    let mut buffer = vec![0u8; 64 * 1024];
    let mut written = 0u64;
    loop {
        let read = response
            .read(&mut buffer)
            .map_err(|e| format!("{url}: {e}"))?;
        if read == 0 {
            break;
        }
        written += read as u64;
        if written > MAX_SERVER_BYTES {
            drop(file);
            let _ = std::fs::remove_file(&temp);
            return Err(format!("{url}: the server file is larger than the 1.5 GB limit."));
        }
        file.write_all(&buffer[..read])
            .map_err(|e| format!("could not write {}: {e}", temp.display()))?;
        on(Step::Bytes(written, total));
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);
    if target.exists() {
        let _ = std::fs::remove_file(target);
    }
    std::fs::rename(&temp, target)
        .map_err(|e| format!("could not place {}: {e}", target.display()))?;
    Ok(written)
}

// ---------------------------------------------------------------- versions ---

/// Game versions a picker can offer, newest first.
pub fn game_versions(kind: ServerKind, include_snapshots: bool) -> Result<Vec<String>, String> {
    match kind {
        ServerKind::Vanilla => {
            let manifest = get_json("https://launchermeta.mojang.com/mc/game/version_manifest_v2.json")?;
            let list = manifest
                .get("versions")
                .and_then(|v| v.as_array())
                .ok_or("the version manifest had no versions")?;
            Ok(list
                .iter()
                .filter(|entry| {
                    include_snapshots
                        || entry.get("type").and_then(|t| t.as_str()) == Some("release")
                })
                .filter_map(|entry| entry.get("id").and_then(|id| id.as_str()).map(str::to_string))
                .collect())
        }
        ServerKind::Fabric => {
            let list = get_json("https://meta.fabricmc.net/v2/versions/game")?;
            Ok(list
                .as_array()
                .ok_or("fabric returned no versions")?
                .iter()
                .filter(|entry| {
                    include_snapshots || entry.get("stable").and_then(|s| s.as_bool()).unwrap_or(false)
                })
                .filter_map(|entry| {
                    entry
                        .get("version")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                })
                .collect())
        }
        ServerKind::Forge => {
            let xml = get_text("https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml")?;
            let mut games: Vec<String> = Vec::new();
            for version in xml_versions(&xml) {
                if let Some((game, _)) = version.split_once('-')
                    && !games.iter().any(|g| g == game)
                {
                    games.push(game.to_string());
                }
            }
            games.reverse();
            Ok(games)
        }
        ServerKind::NeoForge => {
            let xml = get_text("https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml")?;
            let mut games: Vec<String> = Vec::new();
            for version in xml_versions(&xml) {
                let game = neoforge_game(&version);
                if !game.is_empty() && !games.iter().any(|g| g == &game) {
                    games.push(game);
                }
            }
            games.reverse();
            Ok(games)
        }
        ServerKind::Pumpkin => Ok(pumpkin_releases()?
            .into_iter()
            .map(|release| release.tag)
            .collect()),
    }
}

/// Loader builds for one game version, newest first.
pub fn loader_versions(kind: ServerKind, game: &str) -> Result<Vec<String>, String> {
    match kind {
        ServerKind::Fabric => {
            let list = get_json(&format!("https://meta.fabricmc.net/v2/versions/loader/{game}"))?;
            Ok(list
                .as_array()
                .ok_or("fabric returned no loaders")?
                .iter()
                .filter_map(|entry| {
                    entry
                        .get("loader")
                        .and_then(|l| l.get("version"))
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                })
                .collect())
        }
        ServerKind::Forge => {
            let xml = get_text("https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml")?;
            let mut loaders: Vec<String> = xml_versions(&xml)
                .into_iter()
                .filter_map(|version| {
                    version
                        .split_once('-')
                        .filter(|(g, _)| *g == game)
                        .map(|(_, loader)| loader.to_string())
                })
                .collect();
            loaders.reverse();
            Ok(loaders)
        }
        ServerKind::NeoForge => {
            let xml = get_text("https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml")?;
            let mut loaders: Vec<String> = xml_versions(&xml)
                .into_iter()
                .filter(|version| neoforge_game(version) == game)
                .collect();
            loaders.reverse();
            Ok(loaders)
        }
        _ => Ok(Vec::new()),
    }
}

/// NeoForge encodes the game version in its own build number: `20.4.237` is
/// 1.20.4, `21.1.80` is 1.21.1, and the post-1.21 scheme `26.3.0.99` is 26.3.
fn neoforge_game(version: &str) -> String {
    let parts: Vec<&str> = version.split('.').collect();
    if parts.len() < 2 {
        return String::new();
    }
    let major: u32 = parts[0].parse().unwrap_or(0);
    if major == 20 || major == 21 {
        format!("1.{}.{}", parts[0], parts[1])
    } else {
        format!("{}.{}", parts[0], parts[1])
    }
}

fn xml_versions(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<version>") {
        let after = &rest[start + "<version>".len()..];
        let Some(end) = after.find("</version>") else { break };
        let value = after[..end].trim();
        if !value.is_empty() {
            out.push(value.to_string());
        }
        rest = &after[end..];
    }
    out
}

// ----------------------------------------------------------------- pumpkin ---

pub struct PumpkinRelease {
    pub tag: String,
    pub asset: String,
    pub url: String,
}

/// Pumpkin's release list. Only builds that ship a Windows executable are
/// useful here, so the rest are dropped rather than offered and failing later.
pub fn pumpkin_releases() -> Result<Vec<PumpkinRelease>, String> {
    let list = get_json("https://api.github.com/repos/Pumpkin-MC/Pumpkin/releases?per_page=20")?;
    let mut out = Vec::new();
    for release in list.as_array().ok_or("GitHub returned no releases")? {
        let tag = release
            .get("tag_name")
            .and_then(|t| t.as_str())
            .unwrap_or_default()
            .to_string();
        if tag.is_empty() {
            continue;
        }
        let asset = release
            .get("assets")
            .and_then(|a| a.as_array())
            .and_then(|assets| {
                assets.iter().find(|asset| {
                    let name = asset.get("name").and_then(|n| n.as_str()).unwrap_or_default();
                    // The plain X64 build runs everywhere; the `v3` one needs a
                    // recent CPU and is not worth the support cost.
                    name.eq_ignore_ascii_case("pumpkin-X64-Windows.exe")
                })
            });
        if let Some(asset) = asset
            && let (Some(name), Some(url)) = (
                asset.get("name").and_then(|n| n.as_str()),
                asset.get("browser_download_url").and_then(|u| u.as_str()),
            )
        {
            out.push(PumpkinRelease {
                tag,
                asset: name.to_string(),
                url: url.to_string(),
            });
        }
    }
    Ok(out)
}

// ----------------------------------------------------------------- install ---

/// One thing install wants to tell the user. Two variants rather than two
/// callbacks so a single closure can drive both — a progress bar and a status
/// line are the same channel from the caller's side.
pub enum Step {
    Say(String),
    Bytes(u64, Option<u64>),
}

/// Download whatever the kind needs. `on` receives a line per stage and byte
/// counts while a body is moving.
pub fn install(record: &ServerRecord, on: &mut dyn FnMut(Step)) -> Result<(), String> {
    if (!record.game_version.is_empty() && !crate::store::is_safe_segment(&record.game_version))
        || (!record.loader_version.is_empty()
            && !crate::store::is_safe_segment(&record.loader_version))
    {
        return Err("This server record has an invalid game or loader version.".into());
    }
    let dir = dir_of(&record.id);
    std::fs::create_dir_all(&dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    std::fs::create_dir_all(dir.join("mods")).ok();
    std::fs::create_dir_all(dir.join("backups")).ok();

    let cache_dir = super::cache_dir();
    std::fs::create_dir_all(&cache_dir).ok();

    match record.kind {
        ServerKind::Vanilla => {
            let cache_file = cache_dir.join(format!("vanilla-{}.jar", record.game_version));
            let target = dir.join("server.jar");
            on(Step::Say("Resolving the Mojang server jar".into()));
            let (url, sha1) = vanilla_server_url(&record.game_version)?;
            let cached_ok = cache_file.is_file()
                && verify_sha1(&cache_file, sha1.as_deref()).is_ok();
            if cached_ok {
                on(Step::Say("Using cached Mojang server jar".into()));
            } else {
                let _ = std::fs::remove_file(&cache_file);
                on(Step::Say("Downloading the server jar".into()));
                download(&url, &cache_file, on)?;
                if let Err(e) = verify_sha1(&cache_file, sha1.as_deref()) {
                    let _ = std::fs::remove_file(&cache_file);
                    return Err(e);
                }
            }
            std::fs::copy(&cache_file, &target)
                .map_err(|e| format!("could not copy server jar: {e}"))?;
        }
        ServerKind::Fabric => {
            let cache_file = cache_dir.join(format!(
                "fabric-{}-{}.jar",
                record.game_version, record.loader_version
            ));
            let target = dir.join("server.jar");
            if cache_file.is_file() {
                on(Step::Say("Using cached Fabric server launcher".into()));
                std::fs::copy(&cache_file, &target)
                    .map_err(|e| format!("could not copy cached Fabric jar: {e}"))?;
            } else {
                on(Step::Say("Resolving the Fabric server launcher".into()));
                let installer = fabric_installer_version()?;
                let url = format!(
                    "https://meta.fabricmc.net/v2/versions/loader/{}/{}/{installer}/server/jar",
                    record.game_version, record.loader_version
                );
                on(Step::Say("Downloading the Fabric server launcher".into()));
                download(&url, &cache_file, on)?;
                std::fs::copy(&cache_file, &target)
                    .map_err(|e| format!("could not copy Fabric jar: {e}"))?;
            }
        }
        ServerKind::Forge | ServerKind::NeoForge => {
            let req = super::java_requirement(&record.game_version);
            let wanted = req.max(record.java_major).max(17);
            let java = crate::launch::find_java(&dir, Some(wanted))
                .ok_or_else(|| {
                    format!(
                        "{} needs Java {} to install, and none was found. Install a JDK.",
                        record.kind.label(),
                        wanted
                    )
                })?;
            let name = installer_name(record);
            let cache_file = cache_dir.join(&name);
            let installer = dir.join(&name);
            if cache_file.is_file() {
                on(Step::Say("Using cached loader installer".into()));
                std::fs::copy(&cache_file, &installer)
                    .map_err(|e| format!("could not copy cached installer: {e}"))?;
            } else {
                let url = installer_url(record);
                on(Step::Say("Downloading the loader installer".into()));
                download(&url, &cache_file, on)?;
                std::fs::copy(&cache_file, &installer)
                    .map_err(|e| format!("could not copy installer: {e}"))?;
            }
            on(Step::Say(
                "Running the installer".into(),
            ));
            run_installer(&java, &installer, &dir, on)?;
            if super::launch_args_file(record).is_none() {
                return Err("the installer finished but wrote no launch arguments".into());
            }
        }
        ServerKind::Pumpkin => {
            let target = dir.join(executable_name("pumpkin.exe"));
            on(Step::Say("Resolving the Pumpkin build".into()));
            let releases = pumpkin_releases()?;
            let release = if record.game_version.is_empty() {
                releases.first().ok_or("No Pumpkin releases found")?
            } else {
                releases
                    .iter()
                    .find(|r| r.tag == record.game_version)
                    .or_else(|| releases.first())
                    .ok_or_else(|| format!("Pumpkin build {} not found", record.game_version))?
            };
            let cache_file = cache_dir.join(format!("pumpkin-{}.exe", release.tag));
            if cache_file.is_file() {
                on(Step::Say("Using cached Pumpkin build".into()));
                if target.exists() {
                    let _ = std::fs::remove_file(&target);
                }
                std::fs::copy(&cache_file, &target)
                    .map_err(|e| format!("could not copy cached Pumpkin build: {e}"))?;
            } else {
                on(Step::Say(format!("Downloading {}", release.asset)));
                download(&release.url, &cache_file, on)?;
                if target.exists() {
                    let _ = std::fs::remove_file(&target);
                }
                std::fs::copy(&cache_file, &target)
                    .map_err(|e| format!("could not copy Pumpkin build: {e}"))?;
            }
        }
    }

    // A server refuses to start without this file, and the settings page needs
    // a properties file to edit, so both are seeded here rather than at launch.
    let props_path = super::props::path_for(&dir);
    if !props_path.is_file() {
        super::props::Properties::fresh(record.port).save(&props_path)?;
    }
    if record.kind == ServerKind::Pumpkin {
        write_pumpkin_config(record, &dir)?;
    }
    on(Step::Say("Ready".into()));
    Ok(())
}

fn executable_name(asset: &str) -> String {
    // Keep the upstream name minus the platform prefix: `pumpkin.exe` reads
    // better in a folder listing and is what the launch code expects.
    if asset.to_ascii_lowercase().ends_with(".exe") {
        "pumpkin.exe".to_string()
    } else {
        "pumpkin".to_string()
    }
}

fn vanilla_server_url(game: &str) -> Result<(String, Option<String>), String> {
    let manifest = get_json("https://launchermeta.mojang.com/mc/game/version_manifest_v2.json")?;
    let entry = manifest
        .get("versions")
        .and_then(|v| v.as_array())
        .and_then(|versions| {
            versions
                .iter()
                .find(|entry| entry.get("id").and_then(|i| i.as_str()) == Some(game))
        })
        .ok_or_else(|| format!("Mojang does not list version {game}"))?;
    let url = entry
        .get("url")
        .and_then(|u| u.as_str())
        .ok_or("the version entry had no metadata URL")?;
    let meta = get_json(url)?;
    let server = meta
        .get("downloads")
        .and_then(|d| d.get("server"))
        .ok_or_else(|| format!("version {game} has no server download"))?;
    let url = server
        .get("url")
        .and_then(|u| u.as_str())
        .ok_or_else(|| format!("version {game} has no server download"))?
        .to_string();
    let sha1 = server
        .get("sha1")
        .and_then(|s| s.as_str())
        .map(str::to_string);
    Ok((url, sha1))
}

fn file_sha1(path: &Path) -> Option<String> {
    use sha1::{Digest, Sha1};
    let bytes = std::fs::read(path).ok()?;
    Some(format!("{:x}", Sha1::digest(&bytes)))
}

/// Mojang publishes a SHA-1 for every server jar; a cache entry or download
/// that does not match it is corrupt and must not be handed to a JVM.
fn verify_sha1(path: &Path, expected: Option<&str>) -> Result<(), String> {
    let Some(expected) = expected else {
        return Ok(());
    };
    match file_sha1(path) {
        Some(actual) if actual.eq_ignore_ascii_case(expected) => Ok(()),
        Some(_) => Err(format!("{} failed its checksum", path.display())),
        None => Err(format!("could not read {} to verify it", path.display())),
    }
}

fn fabric_installer_version() -> Result<String, String> {
    let list = get_json("https://meta.fabricmc.net/v2/versions/installer")?;
    list.as_array()
        .and_then(|items| items.first())
        .and_then(|first| first.get("version"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| "fabric listed no installer version".to_string())
}

fn installer_url(record: &ServerRecord) -> String {
    match record.kind {
        ServerKind::Forge => format!(
            "https://maven.minecraftforge.net/net/minecraftforge/forge/{game}-{loader}/forge-{game}-{loader}-installer.jar",
            game = record.game_version,
            loader = record.loader_version
        ),
        ServerKind::NeoForge => format!(
            "https://maven.neoforged.net/releases/net/neoforged/neoforge/{loader}/neoforge-{loader}-installer.jar",
            loader = record.loader_version
        ),
        _ => String::new(),
    }
}

fn installer_name(record: &ServerRecord) -> String {
    match record.kind {
        ServerKind::Forge => format!(
            "forge-{}-{}-installer.jar",
            record.game_version, record.loader_version
        ),
        _ => format!("neoforge-{}-installer.jar", record.loader_version),
    }
}

fn run_installer(
    java: &Path,
    installer: &Path,
    dir: &Path,
    on: &mut dyn FnMut(Step),
) -> Result<(), String> {
    let mut command = std::process::Command::new(java);
    command
        .arg("-Djava.awt.headless=true")
        .arg("-jar")
        .arg(installer)
        .arg("--installServer")
        .arg(".")
        .current_dir(dir)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let output = command
        .output()
        .map_err(|e| format!("could not start the installer: {e}"))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    for line in lines.iter().skip(lines.len().saturating_sub(6)) {
        on(Step::Say((*line).to_string()));
    }
    if !output.status.success() {
        return Err(format!(
            "the installer exited with {}",
            output.status.code().unwrap_or(-1)
        ));
    }
    let _ = std::fs::remove_file(installer);
    Ok(())
}

/// Pumpkin writes `pumpkin.toml` on first run; seeding it means the first
/// start already listens where the launcher says it does.
fn write_pumpkin_config(record: &ServerRecord, dir: &Path) -> Result<(), String> {
    let path = dir.join("pumpkin.toml");
    let props_path = super::props::path_for(dir);
    let props = super::props::Properties::load(&props_path);
    let online_mode = props.bool_of("online-mode", true);

    if path.is_file() {
        if let Ok(mut text) = std::fs::read_to_string(&path) {
            let mode_str = format!("online_mode = {}", online_mode);
            if text.contains("online_mode = true") || text.contains("online_mode = false") {
                text = text
                    .replace("online_mode = true", &mode_str)
                    .replace("online_mode = false", &mode_str);
                let _ = std::fs::write(&path, text);
            }
        }
        return Ok(());
    }
    let text = format!(
        "[server]\naddress = \"0.0.0.0:{port}\"\nmotd = \"Hosted from Saturn\"\nmax_players = 20\nonline_mode = {online_mode}\nview_distance = 10\nsimulation_distance = 10\n",
        port = record.port,
        online_mode = online_mode
    );
    std::fs::write(&path, text).map_err(|e| format!("could not write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_versions_reads_every_entry() {
        let xml = "<metadata><versioning><versions><version>a-1</version><version>b-2</version></versions></versioning></metadata>";
        assert_eq!(xml_versions(xml), vec!["a-1".to_string(), "b-2".to_string()]);
    }

    #[test]
    fn neoforge_maps_both_version_eras() {
        assert_eq!(neoforge_game("20.4.237"), "1.20.4");
        assert_eq!(neoforge_game("21.1.80"), "1.21.1");
        assert_eq!(neoforge_game("26.3.0.99"), "26.3");
    }

    #[test]
    fn installer_names_match_the_maven_coordinates() {
        let mut record = ServerRecord {
            id: "x".into(),
            name: "x".into(),
            kind: ServerKind::Forge,
            game_version: "1.20.1".into(),
            loader_version: "47.4.29".into(),
            port: 25565,
            memory_mb: 4096,
            cpu_threads: 0,
            java_major: 17,
            created: 0,
            last_started: None,
            extra_args: Vec::new(),
        };
        assert_eq!(installer_name(&record), "forge-1.20.1-47.4.29-installer.jar");
        assert!(installer_url(&record).ends_with("/forge-1.20.1-47.4.29-installer.jar"));
        record.kind = ServerKind::NeoForge;
        record.loader_version = "21.1.80".into();
        assert_eq!(installer_name(&record), "neoforge-21.1.80-installer.jar");
    }
}

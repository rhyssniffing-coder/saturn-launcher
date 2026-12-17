//! What could be installed: the remote lists, fetched once and cached.
//!
//! This is the *downloadable* half of the version organization. One file,
//! `catalog/available.json`, holds the merged answer from Mojang and each loader
//! site, so opening the Versions page costs one read instead of five HTTP calls,
//! and the launcher still works offline.
//!
//! Every source is optional. A loader site that is down or has changed shape
//! contributes nothing and is named in [`Catalog::errors`] rather than making
//! the whole catalog fail — a player should still see vanilla.
//!
//! Nothing here is playable. An [`Offer`] is a promise about a URL; what is
//! actually on disk lives in [`crate::installed`].

use crate::store::Store;
use crate::version::Loader;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MOJANG_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub const FABRIC_LOADERS: &str = "https://meta.fabricmc.net/v2/versions/loader";
pub const QUILT_LOADERS: &str = "https://meta.quiltmc.org/v3/versions/loader";
pub const NEOFORGE_VERSIONS: &str =
    "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge";
pub const NEOFORGE_MAVEN: &str = "https://maven.neoforged.net/releases/net/neoforged/neoforge";
pub const FORGE_METADATA: &str =
    "https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml";
pub const FORGE_MAVEN: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge";
/// How many recent releases loader builds are offered against.
pub const CATALOG_GAME_LIMIT: usize = 24;
/// How many current snapshots alongside them. Fewer, because they churn weekly
/// and a snapshot loader build is usually what the testing crowd wants.
pub const CATALOG_SNAPSHOT_LIMIT: usize = 8;
/// How old a cached catalog may be before the UI quietly refreshes it.
pub const CATALOG_TTL_SECS: u64 = 60 * 60 * 12;

/// Which release channel a Mojang version belongs to. Mojang's own `type`, with
/// the names a player recognises rather than the ones an API uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Release,
    Snapshot,
    Beta,
    Alpha,
    Old,
}

impl Channel {
    pub fn parse(text: &str) -> Channel {
        match text {
            "release" => Channel::Release,
            "snapshot" => Channel::Snapshot,
            "old_beta" => Channel::Beta,
            "old_alpha" => Channel::Alpha,
            _ => Channel::Old,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Channel::Release => "Release",
            Channel::Snapshot => "Snapshot",
            Channel::Beta => "Beta",
            Channel::Alpha => "Alpha",
            Channel::Old => "Old",
        }
    }
}

/// What an offer installs on top of a vanilla version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OfferKind {
    /// Vanilla Minecraft, straight from Mojang.
    Minecraft(Channel),
    /// A mod loader that needs a Minecraft version of its own first.
    LoaderBuild(Loader),
}

impl OfferKind {
    pub fn loader(self) -> Option<Loader> {
        match self {
            OfferKind::LoaderBuild(loader) => Some(loader),
            OfferKind::Minecraft(_) => None,
        }
    }

    pub fn label(self) -> String {
        match self {
            OfferKind::Minecraft(channel) => format!("Minecraft · {}", channel.label()),
            OfferKind::LoaderBuild(loader) => format!("{} · mod loader", loader.label()),
        }
    }
}

/// One installable thing, named the way the launcher will name its profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    /// The profile id this offer creates, e.g. `26.3` or `fabric-loader-0.16.9-1.21.1`.
    pub id: String,
    pub kind: OfferKind,
    /// The Minecraft version this installs against. Same as `id` for vanilla.
    pub game_version: String,
    /// The loader's own version, when it is one.
    pub loader_version: String,
    /// Where the launchable profile JSON comes from. Mojang's URL for vanilla.
    pub profile_url: String,
    /// For Forge and NeoForge, the installer jar that has to be unpacked first.
    pub installer_url: String,
    pub release_time: String,
    /// A stable build is one the loader project recommends; snapshots do not get one.
    pub recommended: bool,
}

impl Offer {
    /// A short line for a list row: what it is and which game it belongs to.
    pub fn subtitle(&self) -> String {
        match self.kind {
            OfferKind::Minecraft(_) => self.release_time.chars().take(10).collect(),
            OfferKind::LoaderBuild(loader) => {
                format!("{} for {}", self.loader_version, loader.label())
            }
        }
    }

    pub fn is_loader(&self) -> bool {
        matches!(self.kind, OfferKind::LoaderBuild(_))
    }
}

/// The cached answer for every source at once.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    /// Unix seconds of the last successful fetch. Zero means never.
    pub fetched_at: u64,
    pub offers: Vec<Offer>,
    /// Sources that gave nothing this time, named for the UI.
    pub errors: Vec<String>,
}

impl Catalog {
    pub fn cache_path(store: &Store) -> std::path::PathBuf {
        store.catalog().join("available.json")
    }

    /// Read the cache. `None` when there is no usable file yet.
    pub fn load(store: &Store) -> Option<Catalog> {
        let text = std::fs::read_to_string(Self::cache_path(store)).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn save(store: &Store, catalog: &Catalog) -> Result<(), String> {
        let path = Self::cache_path(store);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        crate::config::write_json_atomic(
            &path,
            &serde_json::to_value(catalog).map_err(|e| e.to_string())?,
        )
    }

    pub fn age_secs(&self) -> u64 {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        now.saturating_sub(self.fetched_at)
    }

    pub fn is_stale(&self) -> bool {
        self.fetched_at == 0 || self.age_secs() > CATALOG_TTL_SECS
    }

    /// Offers for one Minecraft version, vanilla first.
    pub fn for_game(&self, game_version: &str) -> Vec<Offer> {
        let mut out: Vec<Offer> = self
            .offers
            .iter()
            .filter(|o| o.game_version == game_version)
            .cloned()
            .collect();
        out.sort_by(|a, b| {
            a.is_loader()
                .cmp(&b.is_loader())
                .then_with(|| b.loader_version.cmp(&a.loader_version))
        });
        out
    }

    pub fn find(&self, id: &str) -> Option<&Offer> {
        self.offers.iter().find(|o| o.id == id)
    }
}

/// Fetch every source and merge. A source that fails is recorded, not fatal.
pub fn fetch() -> Catalog {
    let mut catalog = Catalog {
        fetched_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        ..Default::default()
    };
    let mut notes = Vec::new();

    match get_json(MOJANG_MANIFEST) {
        Ok(value) => catalog.offers.extend(mojang_offers(&value)),
        Err(e) => notes.push(format!("Mojang: {e}")),
    }
    // Offer every game the loader API supports, not an arbitrary recent slice.
    let games: Vec<String> = catalog
        .offers
        .iter()
        .map(|offer| offer.game_version.clone())
        .collect();

    match fabric_offers(&games) {
        Ok(offers) => catalog.offers.extend(offers),
        Err(e) => notes.push(format!("Fabric: {e}")),
    }
    match quilt_offers(&games) {
        Ok(offers) => catalog.offers.extend(offers),
        Err(e) => notes.push(format!("Quilt: {e}")),
    }
    match neoforge_offers() {
        Ok(offers) => catalog.offers.extend(offers),
        Err(e) => notes.push(format!("NeoForge: {e}")),
    }
    match forge_offers() {
        Ok(offers) => catalog.offers.extend(offers),
        Err(e) => notes.push(format!("Forge: {e}")),
    }

    catalog.errors = notes;
    catalog.offers.sort_by(|a, b| {
        crate::version::version_key(&b.game_version)
            .cmp(&crate::version::version_key(&a.game_version))
    });
    catalog
}

/// `fetch` without touching the network twice when the cache is fresh enough.
pub fn load_or_fetch(store: &Store, force: bool) -> Catalog {
    let cached = Catalog::load(store);
    if !force {
        if let Some(cached) = cached.as_ref().filter(|catalog| !catalog.is_stale()) {
            return cached.clone();
        }
    }
    let mut fresh = preserve_failed_sources(fetch(), cached);
    if !fresh.offers.is_empty() {
        if let Err(error) = Catalog::save(store, &fresh) {
            fresh.errors.push(format!("Cache: {error}"));
        }
    }
    fresh
}

fn preserve_failed_sources(mut fresh: Catalog, cached: Option<Catalog>) -> Catalog {
    if let Some(cached) = cached {
        for offer in cached.offers {
            let source = match offer.kind {
                OfferKind::Minecraft(_) => "Mojang",
                OfferKind::LoaderBuild(loader) => loader.label(),
            };
            if fresh.errors.iter().any(|error| error.starts_with(source))
                && !fresh.offers.iter().any(|current| current.id == offer.id)
            {
                fresh.offers.push(offer);
            }
        }
        if !fresh.errors.is_empty() {
            fresh.fetched_at = cached.fetched_at;
        }
    }
    fresh.offers.sort_by(|a, b| {
        crate::version::version_key(&b.game_version)
            .cmp(&crate::version::version_key(&a.game_version))
    });
    fresh
}

// ---- per-source parsing (pure, so each is testable without a network) ------

pub fn mojang_offers(manifest: &serde_json::Value) -> Vec<Offer> {
    let mut out = Vec::new();
    let Some(versions) = manifest.get("versions").and_then(|v| v.as_array()) else {
        return out;
    };
    for entry in versions {
        let (Some(id), Some(url), Some(type_)) = (
            entry.get("id").and_then(|v| v.as_str()),
            entry.get("url").and_then(|v| v.as_str()),
            entry.get("type").and_then(|v| v.as_str()),
        ) else {
            continue;
        };
        out.push(Offer {
            id: id.to_string(),
            kind: OfferKind::Minecraft(Channel::parse(type_)),
            game_version: id.to_string(),
            loader_version: String::new(),
            profile_url: url.to_string(),
            installer_url: String::new(),
            release_time: entry
                .get("releaseTime")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            recommended: type_ == "release",
        });
    }
    out
}

/// Fabric and Quilt both serve a finished profile JSON at
/// `{base}/versions/loader/{game}/{loader}/profile/json`. Both APIs are
/// deliberately the same shape — Quilt forked Fabric's — and neither wants an
/// installer component in the path. `limit` keeps the list to the loaders a
/// player would actually pick.
pub fn loader_meta_offers(
    loader: Loader,
    loaders_json: &serde_json::Value,
    base_url: &str,
    games: &[String],
    limit: usize,
) -> Vec<Offer> {
    let mut out = Vec::new();
    let Some(list) = loaders_json.as_array() else {
        return out;
    };
    let mut picked = 0usize;
    for entry in list {
        // Fabric nests the version under "loader"; Quilt's v3 list is flatter.
        let version = entry
            .get("loader")
            .and_then(|l| l.get("version"))
            .and_then(|v| v.as_str())
            .or_else(|| entry.get("version").and_then(|v| v.as_str()));
        let stable = entry
            .get("loader")
            .and_then(|l| l.get("stable"))
            .and_then(|s| s.as_bool())
            .or_else(|| entry.get("stable").and_then(|s| s.as_bool()))
            .unwrap_or(true);
        let Some(version) = version else { continue };
        if !stable {
            continue;
        }
        picked += 1;
        if picked > limit {
            break;
        }
        for game in games {
            out.push(Offer {
                id: format!("{}-{}-{game}", slug(loader), version),
                kind: OfferKind::LoaderBuild(loader),
                game_version: game.clone(),
                loader_version: version.to_string(),
                profile_url: format!("{base_url}/{game}/{version}/profile/json"),
                installer_url: String::new(),
                release_time: String::new(),
                recommended: true,
            });
        }
    }
    out
}

/// Fabric and Quilt publish only loader lists, so the games come from Mojang's
/// manifest and are passed in.
fn fabric_offers(games: &[String]) -> Result<Vec<Offer>, String> {
    let loaders = get_json(FABRIC_LOADERS)?;
    let games = supported_games(
        &get_json("https://meta.fabricmc.net/v2/versions/game")?,
        games,
    );
    Ok(loader_meta_offers(
        Loader::Fabric,
        &loaders,
        "https://meta.fabricmc.net/v2/versions/loader",
        &games,
        3,
    ))
}

fn quilt_offers(games: &[String]) -> Result<Vec<Offer>, String> {
    let loaders = get_json(QUILT_LOADERS)?;
    let games = supported_games(
        &get_json("https://meta.quiltmc.org/v3/versions/game")?,
        games,
    );
    Ok(loader_meta_offers(
        Loader::Quilt,
        &loaders,
        "https://meta.quiltmc.org/v3/versions/loader",
        &games,
        2,
    ))
}

fn supported_games(value: &serde_json::Value, mojang: &[String]) -> Vec<String> {
    let known: std::collections::HashSet<&str> = mojang.iter().map(String::as_str).collect();
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["version"].as_str())
        .filter(|id| known.contains(id))
        .map(str::to_owned)
        .collect()
}

fn neoforge_offers() -> Result<Vec<Offer>, String> {
    Ok(neoforge_offers_from(&get_json(NEOFORGE_VERSIONS)?))
}

fn forge_offers() -> Result<Vec<Offer>, String> {
    Ok(forge_offers_from(&get_text(FORGE_METADATA)?))
}

/// NeoForge versions are `<mc-major>.<mc-minor>.<build>`, so 21.1.72 is the
/// loader for Minecraft 1.21.1. The mapping is their convention, not arithmetic.
pub fn neoforge_offers_from(value: &serde_json::Value) -> Vec<Offer> {
    let mut out = Vec::new();
    let Some(versions) = value.get("versions").and_then(|v| v.as_array()) else {
        return out;
    };
    for entry in versions.iter().rev() {
        let Some(version) = entry.as_str() else {
            continue;
        };
        let Some(game) = minecraft_from_loader_version(version) else {
            continue;
        };
        out.push(Offer {
            id: format!("neoforge-{version}"),
            kind: OfferKind::LoaderBuild(Loader::NeoForge),
            game_version: game,
            loader_version: version.to_string(),
            profile_url: String::new(),
            installer_url: format!("{NEOFORGE_MAVEN}/{version}/neoforge-{version}-installer.jar"),
            release_time: String::new(),
            recommended: false,
        });
    }
    out
}

/// Forge ids are already `<game>-<build>`, so the game version is the prefix.
pub fn forge_offers_from(xml: &str) -> Vec<Offer> {
    let mut out = Vec::new();
    for version in maven_metadata_versions(xml) {
        let Some((game, _)) = version.split_once('-') else {
            continue;
        };
        out.push(Offer {
            id: format!("forge-{version}"),
            kind: OfferKind::LoaderBuild(Loader::Forge),
            game_version: game.to_string(),
            loader_version: version.clone(),
            profile_url: String::new(),
            installer_url: format!("{FORGE_MAVEN}/{version}/forge-{version}-installer.jar"),
            release_time: String::new(),
            recommended: false,
        });
    }
    out
}

/// `21.1.72` -> `1.21.1`, `1.20.2.98` -> `1.20.2`. Only the leading components
/// matter; a loader build never changes the game.
pub fn minecraft_from_loader_version(version: &str) -> Option<String> {
    let parts: Vec<&str> = version.split('.').collect();
    if parts.len() < 3 {
        return None;
    }
    let (major, minor, patch) = (parts[0], parts[1], parts[2]);
    for part in [major, minor] {
        if part.parse::<u32>().is_err() {
            return None;
        }
    }
    // NeoForge numbered itself 21.x for Minecraft 1.21.x; Forge and older ids
    // already begin with the game's own `1`.
    if major == "1" {
        if patch.parse::<u32>().is_err() {
            return None;
        }
        Some(format!("1.{minor}.{patch}"))
    } else {
        Some(format!("1.{major}.{minor}"))
    }
}

/// The `<version>` elements of a maven-metadata.xml, in file order.
pub fn maven_metadata_versions(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Some(start) = xml.find("<versioning>") else {
        return out;
    };
    let block = &xml[start..];
    let mut rest = block;
    while let Some(open) = rest.find("<version>") {
        rest = &rest[open + "<version>".len()..];
        let Some(close) = rest.find("</version>") else {
            break;
        };
        out.push(rest[..close].trim().to_string());
        rest = &rest[close + "</version>".len()..];
    }
    out
}

fn slug(loader: Loader) -> String {
    match loader {
        Loader::Fabric => "fabric-loader",
        Loader::Quilt => "quilt-loader",
        Loader::Forge => "forge",
        Loader::NeoForge => "neoforge",
        Loader::LiteLoader => "liteloader",
        Loader::OptiFine => "optifine",
        Loader::Vanilla | Loader::Other => "loader",
    }
    .to_string()
}

fn get_json(url: &str) -> Result<serde_json::Value, String> {
    let text = get_text(url)?;
    serde_json::from_str(&text).map_err(|e| format!("bad JSON: {e}"))
}

fn get_text(url: &str) -> Result<String, String> {
    let resp = reqwest::blocking::Client::builder()
        .user_agent("saturn-launcher")
        .connect_timeout(std::time::Duration::from_secs(8))
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?
        .get(url)
        .send()
        .map_err(|e| format!("unreachable: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("HTTP {status}"));
    }
    resp.text().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{
      "latest": {"release":"1.21.1","snapshot":"25w03a"},
      "versions": [
        {"id":"1.21.1","url":"https://meta/1.21.1.json","type":"release","releaseTime":"2024-08-08T09:00:00+00:00"},
        {"id":"25w03a","url":"https://meta/25w03a.json","type":"snapshot","releaseTime":"2025-01-18T09:00:00+00:00"},
        {"id":"b1.7.3","url":"https://meta/b1.7.3.json","type":"old_beta","releaseTime":"2011-07-13T09:00:00+00:00"},
        {"id":"broken","type":"release"}
      ]
    }"#;

    fn manifest() -> serde_json::Value {
        serde_json::from_str(MANIFEST).unwrap()
    }

    #[test]
    fn the_manifest_becomes_one_offer_per_usable_version() {
        let offers = mojang_offers(&manifest());
        // The entry with no url is skipped rather than made into an offer that
        // could never install.
        assert_eq!(offers.len(), 3);
        let first = offers.iter().find(|o| o.id == "1.21.1").unwrap();
        assert_eq!(first.kind, OfferKind::Minecraft(Channel::Release));
        assert_eq!(first.game_version, "1.21.1");
        assert!(first.recommended);
        assert_eq!(
            offers.iter().find(|o| o.id == "25w03a").unwrap().kind,
            OfferKind::Minecraft(Channel::Snapshot)
        );
        assert_eq!(
            offers.iter().find(|o| o.id == "b1.7.3").unwrap().kind,
            OfferKind::Minecraft(Channel::Beta)
        );
        assert_eq!(first.subtitle(), "2024-08-08");
    }

    #[test]
    fn an_empty_or_wrong_shaped_manifest_gives_nothing_instead_of_panicking() {
        assert!(mojang_offers(&serde_json::json!({})).is_empty());
        assert!(mojang_offers(&serde_json::json!({"versions": "nope"})).is_empty());
    }

    #[test]
    fn neoforge_versions_map_onto_their_game() {
        assert_eq!(
            minecraft_from_loader_version("21.1.72").as_deref(),
            Some("1.21.1")
        );
        assert_eq!(
            minecraft_from_loader_version("1.20.2.98").as_deref(),
            Some("1.20.2")
        );
        assert_eq!(minecraft_from_loader_version("21.4"), None);
        assert_eq!(minecraft_from_loader_version("x.y.z"), None);

        let offers = neoforge_offers_from(&serde_json::json!({"versions": ["21.1.70", "21.1.72"]}));
        assert_eq!(offers.len(), 2);
        // Newest last in the API, newest first here.
        assert_eq!(offers[0].loader_version, "21.1.72");
        assert_eq!(offers[0].game_version, "1.21.1");
        assert_eq!(offers[0].kind, OfferKind::LoaderBuild(Loader::NeoForge));
        assert!(
            offers[0]
                .installer_url
                .ends_with("neoforge-21.1.72-installer.jar")
        );
        assert!(offers[0].is_loader());
    }

    #[test]
    fn forge_ids_already_name_their_game() {
        let xml = r#"<?xml version="1.0"?>
          <metadata><groupId>net.minecraftforge</groupId><artifactId>forge</artifactId>
          <versioning><latest>1.20.1-47.2.0</latest>
          <versions><version>1.19.2-43.4.0</version>
                   <version>1.20.1-47.2.0</version></versions>
          <lastUpdated>20240101</lastUpdated></versioning></metadata>"#;
        let versions = maven_metadata_versions(xml);
        assert_eq!(versions, vec!["1.19.2-43.4.0", "1.20.1-47.2.0"]);
        let offers = forge_offers_from(xml);
        assert_eq!(offers.len(), 2);
        assert_eq!(offers[1].game_version, "1.20.1");
        assert_eq!(offers[1].loader_version, "1.20.1-47.2.0");
        assert_eq!(offers[1].kind, OfferKind::LoaderBuild(Loader::Forge));
        assert!(
            offers[1]
                .installer_url
                .ends_with("forge-1.20.1-47.2.0-installer.jar")
        );
        // No tags from outside the <versions> block leak in.
        assert!(
            !versions
                .iter()
                .any(|v| v.contains("latest") || v.contains("20240101"))
        );
    }

    #[test]
    fn a_versioning_block_that_is_not_there_yields_no_versions() {
        assert!(maven_metadata_versions("<metadata/>").is_empty());
        assert!(maven_metadata_versions("").is_empty());
    }

    #[test]
    fn loader_offers_use_the_two_component_profile_path() {
        let loaders = serde_json::json!([
            {"loader": {"version": "0.16.9", "stable": true}},
            {"loader": {"version": "0.17.0", "stable": false}}
        ]);
        let games: Vec<String> = vec!["1.21.1".into(), "26.3".into()];
        let offers = loader_meta_offers(
            Loader::Fabric,
            &loaders,
            "https://meta.fabricmc.net/v2/versions/loader",
            &games,
            3,
        );
        // The unstable loader is left out; two games x one stable loader.
        assert_eq!(offers.len(), 2);
        assert_eq!(offers[0].id, "fabric-loader-0.16.9-1.21.1");
        // Verified against the live API: a third installer segment 404s.
        assert_eq!(
            offers[0].profile_url,
            "https://meta.fabricmc.net/v2/versions/loader/1.21.1/0.16.9/profile/json"
        );
        assert_eq!(offers[0].subtitle(), "0.16.9 for Fabric");
        assert!(offers[0].is_loader());

        // Quilt's flat list shape reads with the same helper.
        let quilt = serde_json::json!([{"version": "0.26.0"}]);
        let offers = loader_meta_offers(
            Loader::Quilt,
            &quilt,
            "https://meta.quiltmc.org/v3/versions/loader",
            &games,
            2,
        );
        assert_eq!(offers.len(), 2);
        assert_eq!(offers[0].id, "quilt-loader-0.26.0-1.21.1");

        // A loader list that is not a list gives nothing rather than panicking.
        assert!(
            loader_meta_offers(
                Loader::Fabric,
                &serde_json::json!({}),
                "https://x",
                &games,
                3
            )
            .is_empty()
        );
    }

    #[test]
    fn the_catalog_groups_what_belongs_to_one_game() {
        let mut catalog = Catalog::default();
        catalog.offers = vec![
            Offer {
                id: "1.21.1".into(),
                kind: OfferKind::Minecraft(Channel::Release),
                game_version: "1.21.1".into(),
                loader_version: String::new(),
                profile_url: "u".into(),
                installer_url: String::new(),
                release_time: String::new(),
                recommended: true,
            },
            Offer {
                id: "quilt-1".into(),
                kind: OfferKind::LoaderBuild(Loader::Quilt),
                game_version: "1.21.1".into(),
                loader_version: "0.26.0".into(),
                profile_url: "u".into(),
                installer_url: String::new(),
                release_time: String::new(),
                recommended: true,
            },
            Offer {
                id: "fabric-1".into(),
                kind: OfferKind::LoaderBuild(Loader::Fabric),
                game_version: "1.21.1".into(),
                loader_version: "0.9.0".into(),
                profile_url: "u".into(),
                installer_url: String::new(),
                release_time: String::new(),
                recommended: true,
            },
            Offer {
                id: "26.3".into(),
                kind: OfferKind::Minecraft(Channel::Release),
                game_version: "26.3".into(),
                loader_version: String::new(),
                profile_url: "u".into(),
                installer_url: String::new(),
                release_time: String::new(),
                recommended: true,
            },
        ];
        let for_game = catalog.for_game("1.21.1");
        assert_eq!(for_game.len(), 3);
        // Vanilla first, so the obvious choice is the top row.
        assert!(!for_game[0].is_loader());
        assert_eq!(catalog.find("26.3").unwrap().game_version, "26.3");
        assert!(catalog.find("nope").is_none());
        assert!(catalog.is_stale(), "a never-fetched catalog is stale");
    }

    #[test]
    fn a_cached_catalog_round_trips_and_ages() {
        let mut catalog = Catalog::default();
        catalog.fetched_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        catalog.offers.push(Offer {
            id: "1.21.1".into(),
            kind: OfferKind::Minecraft(Channel::Release),
            game_version: "1.21.1".into(),
            loader_version: String::new(),
            profile_url: "u".into(),
            installer_url: String::new(),
            release_time: "2024-08-08T09:00:00Z".into(),
            recommended: true,
        });
        let text = serde_json::to_string(&catalog).unwrap();
        let back: Catalog = serde_json::from_str(&text).unwrap();
        assert_eq!(back.offers.len(), 1);
        assert!(!back.is_stale(), "a just-fetched catalog is fresh");
        assert!(back.age_secs() < 5);
    }

    #[test]
    fn failed_sources_keep_cached_offers() {
        let cached = Catalog {
            fetched_at: 12,
            offers: mojang_offers(&manifest()),
            errors: vec![],
        };
        let fresh = Catalog {
            fetched_at: 24,
            offers: vec![],
            errors: vec!["Mojang: offline".into()],
        };
        let restored = preserve_failed_sources(fresh, Some(cached));
        assert_eq!(restored.offers.len(), 3);
        assert_eq!(restored.fetched_at, 12);
        assert_eq!(restored.errors, vec!["Mojang: offline"]);
    }

    #[test]
    fn loader_games_are_intersected_not_guessed() {
        let games = vec!["1.21.1".into(), "1.7.10".into(), "25w03a".into()];
        assert_eq!(
            supported_games(
                &serde_json::json!([{"version":"1.21.1"},{"version":"25w03a"},{"version":"unknown"}]),
                &games
            ),
            vec!["1.21.1", "25w03a"]
        );
    }
}

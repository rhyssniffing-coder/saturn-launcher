//! The "version not installed yet" path.
//!
//! `saturn install <version>` makes this machine able to launch a Minecraft
//! version: it pulls the version profile, the client jar, every library and
//! native jar, and the asset index and its objects, verifying each against the
//! SHA-1 recorded in Mojang's manifest. It is resumable: a file already present
//! and matching its SHA-1 is skipped, so an interrupted install picks up where
//! it stopped.
//!
//! # Where the game files come from
//!
//! Nothing here ships or re-hosts Minecraft content. Every byte is fetched at
//! run time straight from Mojang's own servers into the user's store, from the
//! same public URLs the official launcher uses, and each file is checked against
//! the hash in the manifest before it is put in place. That is the whole policy:
//! no mirror of ours, no unverified jar, nothing Mojang does not publish openly.
//!
//! Mojang's EULA requires the user to own the game. This module cannot verify
//! that and does not pretend to — the account section is where an owned copy is
//! asserted, and an offline identity is only ever offered for servers running
//! with `online-mode=false`.
//!
//! The split that does matter here is by *shape*, because it decides how the
//! work is scheduled and what the UI can honestly promise before it starts:
//!
//! * **One-off files.** The profile JSON, the client jar, libraries and natives.
//!   A version needs each once, however many instances use it.
//! * **Content-addressed assets.** `assets/objects/<2 hex>/<hash>`: tens of
//!   thousands of small files shared by every version, where the cost is round
//!   trips rather than bandwidth, so they are fetched in parallel.

use crate::version::{self, Library, MinecraftDir};
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Mojang's public version manifest.
pub const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
/// The vanilla asset store for individual objects.
pub const ASSET_OBJECTS_URL: &str = "https://resources.download.minecraft.net";
/// How many objects to fetch at once. Small files, so concurrency beats size.
pub const ASSET_WORKERS: usize = 4;

#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub download_workers: usize,
}
impl Default for InstallOptions {
    fn default() -> Self {
        Self {
            download_workers: ASSET_WORKERS,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("could not reach {url}: {source}")]
    Network {
        url: String,
        #[source]
        source: reqwest::Error,
    },
    #[error("bad response: {0}")]
    BadData(String),
    #[error("could not read {url}: {source}")]
    Stream {
        url: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{0} is not a version in Mojang's manifest")]
    UnknownVersion(String),
    #[error("could not write {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path} downloaded with the wrong SHA-1 (expected {expected}, got {got})")]
    Checksum {
        path: PathBuf,
        expected: String,
        got: String,
    },
}

/// What one entry in a version profile points at. The kind is what the UI
/// reports and what decides the order files are fetched in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The per-version profile JSON.
    VersionJson,
    /// A Maven library jar on the classpath.
    Library,
    /// A platform native jar (LWJGL etc.) that gets unpacked.
    Native,
    /// The asset index JSON (a manifest of hashes).
    AssetIndex,
    /// The version's client jar.
    ClientJar,
}

impl Kind {
    pub fn label(&self) -> &'static str {
        match self {
            Kind::VersionJson => "profile",
            Kind::Library => "library",
            Kind::Native => "native",
            Kind::AssetIndex => "asset index",
            Kind::ClientJar => "client jar",
        }
    }
}

/// One file an install wants on disk, its provenance, and whether it is already
/// present and verified.
#[derive(Debug, Clone)]
pub struct Download {
    pub kind: Kind,
    /// Short human name (the library coordinate or the file name).
    pub name: String,
    pub url: String,
    pub dest: PathBuf,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    /// Already present and matching `sha1` (or `size` when no hash is given).
    pub present: bool,
}

impl Download {
    /// Bytes this entry would put on the wire: zero when already verified.
    pub fn fetch_bytes(&self) -> u64 {
        if self.present {
            0
        } else {
            self.size.unwrap_or(0)
        }
    }
}

/// One asset object named by an index: its hash *is* its identity and its path,
/// so it needs no URL of its own and no name beyond the hash.
#[derive(Debug, Clone)]
pub struct AssetRef {
    pub hash: String,
    pub size: u64,
}

impl AssetRef {
    /// `objects/ab/abcdef…` — Mojang's own two-level split, which exists to keep
    /// any one folder from holding tens of thousands of files.
    pub fn path_in(&self, assets: &Path) -> PathBuf {
        assets
            .join("objects")
            .join(&self.hash[..2])
            .join(&self.hash)
    }

    pub fn url(&self) -> String {
        format!("{}/{}/{}", ASSET_OBJECTS_URL, &self.hash[..2], self.hash)
    }
}

/// The full picture of one version, built before anything is written.
#[derive(Debug, Clone)]
pub struct Plan {
    pub version: String,
    /// The manifest URL for this version's profile JSON.
    pub profile_url: String,
    pub downloads: Vec<Download>,
    /// Summarised from the asset index rather than enumerated, so describing an
    /// install stays cheap; the objects are walked only when it runs.
    pub asset_objects_bytes: u64,
    pub asset_objects_files: usize,
}

impl Plan {
    /// Bytes the installer would put on the wire for the one-off files.
    pub fn download_bytes(&self) -> u64 {
        self.downloads.iter().map(Download::fetch_bytes).sum()
    }

    /// Everything owed, assets included, for the "this will take" line.
    pub fn total_bytes(&self) -> u64 {
        self.download_bytes() + self.asset_objects_bytes
    }

    pub fn missing_count(&self) -> usize {
        self.downloads.iter().filter(|d| !d.present).count()
    }
}

/// The answer the GUI asks before offering to launch: is this version installed,
/// and if not, what is missing. Offline: it only inspects the disk, never the
/// network, so it is cheap enough to call per frame.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Readiness {
    pub version: String,
    pub profile_json: bool,
    pub client_jar: bool,
    pub libraries_total: usize,
    pub libraries_missing: usize,
    pub natives_missing: usize,
    pub asset_index_id: String,
    pub asset_index_present: bool,
    /// The asset objects are on disk, so the version has been fetched or played.
    pub assets_present: bool,
    pub prepared: bool,
    pub prepared_path: Option<PathBuf>,
    /// Every gap, phrased the way `ResolvedVersion::missing` phrases them.
    pub missing: Vec<String>,
    /// Some gap is a file Mojang publishes and this machine does not have yet,
    /// so `install` would close it.
    pub needs_download: bool,
    /// A JVM can start this version from what is on disk.
    pub java_ready: bool,
    /// The native engine can start it too, which additionally needs prepared
    /// files for this exact version.
    pub native_ready: bool,
}

/// Inspect one version on disk. `prepared` is the resources folder the config
/// points at (the native engine's input); pass `None` to look only at the store.
pub fn readiness(mc: &MinecraftDir, id: &str, prepared: Option<&Path>) -> Readiness {
    let profile_json = mc
        .versions_dir()
        .join(id)
        .join(format!("{id}.json"))
        .is_file();

    let mut libraries_total = 0usize;
    let mut libraries_missing = 0usize;
    let mut natives_missing = 0usize;
    let mut missing = Vec::new();
    let mut asset_index_id = String::new();
    // A loader profile has no jar of its own; `resolve` walks its chain and
    // finds the vanilla one, so that path — not `<id>.jar` — is the honest
    // answer. Reading only the literal name made every Fabric profile look
    // broken next to the vanilla version it runs on.
    let mut jar_path: Option<PathBuf> = None;

    match mc.resolve(id) {
        Ok(v) => {
            asset_index_id = v.asset_index_id.clone();
            jar_path = Some(v.client_jar.clone());
            for m in &v.missing {
                if m.ends_with("(native)") {
                    natives_missing += 1;
                } else if !m.ends_with("(client)") {
                    libraries_missing += 1;
                }
                missing.push(m.clone());
            }
            libraries_total = v
                .libraries
                .iter()
                .filter(|l| version::rules_allow(l.rules.as_deref()))
                .count();
            // `resolve` reports the jar as a missing entry; treat that as "absent".
        }
        Err(_) => {
            // Not even a profile on disk: nothing is installed yet.
        }
    }

    let client_jar = jar_path.as_ref().map(|p| p.is_file()).unwrap_or_else(|| {
        mc.versions_dir()
            .join(id)
            .join(format!("{id}.jar"))
            .is_file()
    });
    if !client_jar {
        let note = if id.is_empty() {
            "client jar".to_string()
        } else {
            format!("{id}.jar (client)")
        };
        if !missing.iter().any(|m| *m == note) {
            missing.push(note);
        }
    }

    let index_path = mc
        .assets_dir()
        .join("indexes")
        .join(format!("{asset_index_id}.json"));
    let asset_index_present = !asset_index_id.is_empty() && index_path.is_file();
    let assets_present = mc.assets_dir().join("objects").is_dir()
        && std::fs::read_dir(mc.assets_dir().join("objects"))
            .map(|mut it| it.next().is_some())
            .unwrap_or(false);

    let prepared_path = prepared.map(|p| p.to_path_buf());
    let prepared_ok = prepared_path.as_ref().is_some_and(|p| p.is_dir());

    let java_ready = profile_json
        && client_jar
        && libraries_missing == 0
        && natives_missing == 0
        && asset_index_present
        && assets_present;

    Readiness {
        version: id.to_string(),
        profile_json,
        client_jar,
        libraries_total,
        libraries_missing,
        natives_missing,
        asset_index_id,
        asset_index_present,
        assets_present,
        prepared: prepared_ok,
        prepared_path,
        needs_download: !profile_json
            || !client_jar
            || libraries_missing > 0
            || natives_missing > 0
            || !asset_index_present
            || !assets_present,
        java_ready,
        native_ready: java_ready && prepared_ok,
        missing,
    }
}

// ---------------------------------------------------------------------------
// Download enumeration (pure: no network, so it is unit-testable).
// ---------------------------------------------------------------------------

/// Build the whole download set for one already-fetched version profile, marking
/// what is already present and verified on disk. Uses Mojang's own rules to drop
/// foreign-platform libraries and pick the right native classifier.
pub fn enumerate(mc: &MinecraftDir, id: &str, profile_url: &str, json: &Value) -> Plan {
    let mut downloads = Vec::new();

    // The profile JSON itself, so a bare `.minecraft` grows a launchable profile.
    let json_dest = mc.versions_dir().join(id).join(format!("{id}.json"));
    downloads.push(checked(
        Kind::VersionJson,
        format!("{id}.json"),
        profile_url.to_string(),
        json_dest,
        sha1_of_url(profile_url),
        None,
    ));

    // The client jar: the one large file, fetched with the rest.
    if let Some(client) = json.get("downloads").and_then(|d| d.get("client")) {
        if let Some(url) = client.get("url").and_then(|u| u.as_str()) {
            downloads.push(checked(
                Kind::ClientJar,
                format!("{id}.jar"),
                url.to_string(),
                mc.versions_dir().join(id).join(format!("{id}.jar")),
                client
                    .get("sha1")
                    .and_then(|s| s.as_str())
                    .map(str::to_string),
                client.get("size").and_then(|s| s.as_u64()),
            ));
        }
    }

    // Libraries + natives. Deserialised with the launcher's own model so rule and
    // native handling matches what `resolve` will later expect on the classpath.
    if let Some(libs) = json.get("libraries").and_then(|l| l.as_array()) {
        for raw in libs {
            let Ok(lib) = serde_json::from_value::<Library>(raw.clone()) else {
                continue;
            };
            if !version::rules_allow(lib.rules.as_deref()) {
                continue;
            }
            let Some(dl) = &lib.downloads else {
                if let Some(path) = version::maven_path(&lib.name) {
                    let base = raw
                        .get("url")
                        .and_then(Value::as_str)
                        .unwrap_or("https://libraries.minecraft.net/");
                    let relative = path.to_string_lossy().replace('\\', "/");
                    downloads.push(checked(
                        Kind::Library,
                        lib.name.clone(),
                        format!("{}/{relative}", base.trim_end_matches('/')),
                        mc.libraries_dir().join(path),
                        None,
                        None,
                    ));
                }
                continue;
            };

            // Native classifier jar (unpacked at launch, not classpathed).
            if let Some(natives) = &lib.natives {
                if let Some(tpl) = natives.get(version::os_name()) {
                    let classifier = tpl.replace("${arch}", arch_bits());
                    if let Some(art) = dl.classifiers.as_ref().and_then(|c| c.get(&classifier)) {
                        downloads.push(checked(
                            Kind::Native,
                            format!("{} ({classifier})", lib.name),
                            art.url.clone(),
                            mc.libraries_dir()
                                .join(version::artifact_path(art, &lib.name)),
                            art.sha1.clone(),
                            art.size,
                        ));
                    }
                }
            }

            if let Some(art) = &dl.artifact {
                downloads.push(checked(
                    Kind::Library,
                    lib.name.clone(),
                    art.url.clone(),
                    mc.libraries_dir()
                        .join(version::artifact_path(art, &lib.name)),
                    art.sha1.clone(),
                    art.size,
                ));
            }
        }
    }

    // Asset index JSON. Its objects are enumerated separately, and only when the
    // index is already on disk: naming 150k files is install work, not the work
    // of describing an install.
    let mut asset_objects_bytes = 0u64;
    let mut asset_objects_files = 0usize;
    if let Some(index) = json.get("assetIndex") {
        if let (Some(url), Some(id_field)) = (
            index.get("url").and_then(|u| u.as_str()),
            index.get("id").and_then(|i| i.as_str()),
        ) {
            downloads.push(checked(
                Kind::AssetIndex,
                format!("assets/{}.json", id_field),
                url.to_string(),
                mc.assets_dir()
                    .join("indexes")
                    .join(format!("{id_field}.json")),
                index
                    .get("sha1")
                    .and_then(|s| s.as_str())
                    .map(str::to_string),
                index.get("size").and_then(|s| s.as_u64()),
            ));
            asset_objects_bytes = index.get("totalSize").and_then(|t| t.as_u64()).unwrap_or(0);
            if let Some(owed) = owed_assets(mc, id_field) {
                asset_objects_files = owed.len();
                asset_objects_bytes = owed.iter().map(|a| a.size).sum();
            }
        }
    }

    Plan {
        version: id.to_string(),
        profile_url: profile_url.to_string(),
        downloads,
        asset_objects_bytes,
        asset_objects_files,
    }
}

/// Unique content-addressed objects, including legacy virtual indexes.
pub fn assets_in(index_json: &Value) -> Vec<AssetRef> {
    let Some(objects) = index_json.get("objects").and_then(|o| o.as_object()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(objects.len());
    let mut seen = std::collections::HashSet::new();
    for entry in objects.values() {
        let (Some(hash), Some(size)) = (
            entry.get("hash").and_then(|h| h.as_str()),
            entry.get("size").and_then(|s| s.as_u64()),
        ) else {
            continue;
        };
        // The path split assumes a real SHA-1; a short or odd value would panic
        // the slicing below, so such an entry is skipped rather than trusted.
        if hash.len() != 40 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        if seen.insert(hash.to_ascii_lowercase()) {
            out.push(AssetRef {
                hash: hash.to_ascii_lowercase(),
                size,
            });
        }
    }
    out
}

/// The objects still missing from the pool, read from an index already on disk.
/// `None` when the index is not there yet, so a caller can fall back to the
/// summary numbers in the profile.
pub fn owed_assets(mc: &MinecraftDir, index_id: &str) -> Option<Vec<AssetRef>> {
    let path = mc
        .assets_dir()
        .join("indexes")
        .join(format!("{index_id}.json"));
    let text = std::fs::read_to_string(&path).ok()?;
    let json: Value = serde_json::from_str(&text).ok()?;
    let assets = assets_in(&json);
    let assets_dir = mc.assets_dir();
    Some(
        assets
            .into_iter()
            .filter(|asset| {
                let dest = asset.path_in(&assets_dir);
                !dest.is_file()
                    || dest
                        .metadata()
                        .map(|m| m.len() != asset.size)
                        .unwrap_or(true)
            })
            .collect(),
    )
}

fn checked(
    kind: Kind,
    name: String,
    url: String,
    dest: PathBuf,
    sha1: Option<String>,
    size: Option<u64>,
) -> Download {
    let present = file_verified(&dest, sha1.as_deref())
        && size.is_none_or(|size| dest.metadata().is_ok_and(|m| m.len() == size));
    Download {
        kind,
        name,
        url,
        dest,
        sha1,
        size,
        present,
    }
}

/// Mojang's version-manifest URLs end in `.../<sha1>/<file>`, so the profile JSON's
/// own hash is readable straight off its URL — no need to hash what we just fetched.
fn sha1_of_url(url: &str) -> Option<String> {
    url.split('/')
        .rev()
        .nth(1)
        .filter(|s| s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit()))
        .map(str::to_string)
}

fn arch_bits() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "64"
    } else {
        "32"
    }
}

// ---------------------------------------------------------------------------
// Verification + fetching (impure).
// ---------------------------------------------------------------------------

/// True when `path` exists and its SHA-1 matches `sha1` (or its size matches when
/// only a size is known). A file with no expected hash is taken on trust once.
pub fn file_verified(path: &Path, sha1: Option<&str>) -> bool {
    match sha1 {
        Some(want) => sha1_hex(path).as_deref() == Some(want),
        None => path.is_file(),
    }
}

/// Streaming SHA-1 of a file, so a 400 MB jar never lands fully in memory.
pub fn sha1_hex(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha1::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn client() -> Result<reqwest::blocking::Client, InstallError> {
    reqwest::blocking::Client::builder()
        .user_agent("saturn-launcher")
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| InstallError::BadData(e.to_string()))
}

fn get_bytes(url: &str) -> Result<Vec<u8>, InstallError> {
    let resp = client()?
        .get(url)
        .send()
        .map_err(|e| InstallError::Network {
            url: url.to_string(),
            source: e,
        })?;
    let status = resp.status();
    if !status.is_success() {
        return Err(InstallError::BadData(format!("{url} -> HTTP {status}")));
    }
    resp.bytes()
        .map(|b| b.to_vec())
        .map_err(|e| InstallError::Network {
            url: url.to_string(),
            source: e,
        })
}

/// Fetch the manifest and pick out this version's profile URL.
pub fn profile_url_for(id: &str) -> Result<String, InstallError> {
    let raw = get_bytes(MANIFEST_URL)?;
    let value: Value = serde_json::from_slice(&raw)
        .map_err(|e| InstallError::BadData(format!("version manifest: {e}")))?;
    let url = value
        .get("versions")
        .and_then(|v| v.as_array())
        .and_then(|vs| {
            vs.iter()
                .find(|entry| entry.get("id").and_then(|i| i.as_str()) == Some(id))
                .and_then(|entry| entry.get("url").and_then(|u| u.as_str()))
        })
        .ok_or_else(|| InstallError::UnknownVersion(id.to_string()))?;
    Ok(url.to_string())
}

/// Write bytes to `dest` via a sibling temp file, then rename, so a half-written
/// download never masquerades as a complete one. Every `dest` is under the user's
/// own `.minecraft`; nothing here reaches the vendored engine tree.
fn write_verified(dest: &Path, bytes: &[u8], sha1: Option<&str>) -> Result<(), InstallError> {
    if let Some(want) = sha1 {
        let mut hasher = Sha1::new();
        hasher.update(bytes);
        let got = hex(&hasher.finalize());
        if got != want {
            return Err(InstallError::Checksum {
                path: dest.to_path_buf(),
                expected: want.to_string(),
                got,
            });
        }
    }
    // Reuse the atomic, link-checked writer. Never remove the current metadata
    // before its verified replacement has reached disk.
    crate::config::write_bytes_atomic(dest, bytes).map_err(InstallError::BadData)
}

/// Where an install has got to. Ordered, so a UI can show a track rather than a
/// spinner, and so a resumed run can say which part it is back for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Manifest,
    Profile,
    Libraries,
    ClientJar,
    AssetIndex,
    Assets,
    Done,
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Stage::Manifest => "reading the version list",
            Stage::Profile => "reading the version profile",
            Stage::Libraries => "libraries",
            Stage::ClientJar => "client jar",
            Stage::AssetIndex => "asset list",
            Stage::Assets => "assets",
            Stage::Done => "done",
        }
    }
}

/// Counters a caller paints a progress bar from. Files and bytes are both here
/// because assets are many small files and the jar is one large one — either can
/// be the thing a player is waiting on.
#[derive(Debug, Clone)]
pub struct Progress {
    pub stage: Stage,
    pub done: usize,
    pub total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current: String,
}

impl Progress {
    /// 0.0 to 1.0 for this stage; 1.0 when a stage has nothing to do.
    pub fn fraction(&self) -> f32 {
        if self.stage == Stage::Done {
            return 1.0;
        }
        if self.bytes_total > 0 {
            return (self.bytes_done as f32 / self.bytes_total as f32).clamp(0.0, 1.0);
        }
        if self.total == 0 {
            return 0.0;
        }
        (self.done as f32 / self.total as f32).clamp(0.0, 1.0)
    }
}

/// Fetch one file straight to disk, hashing on the way past so a 400 MB jar is
/// never held in memory, and counting bytes as they land.
pub(crate) fn stream_to(
    http: &reqwest::blocking::Client,
    dl: &Download,
    on_bytes: &mut dyn FnMut(u64),
) -> Result<(), InstallError> {
    let url = reqwest::Url::parse(&dl.url).map_err(|e| InstallError::BadData(e.to_string()))?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err(InstallError::BadData(
            "Downloads require HTTPS URLs without credentials.".into(),
        ));
    }
    crate::instances::reject_links(&dl.dest).map_err(InstallError::BadData)?;
    if let Some(parent) = dl.dest.parent() {
        std::fs::create_dir_all(parent).map_err(|source| InstallError::Io {
            path: parent.into(),
            source,
        })?;
    }
    // Stable sibling name preserves an interrupted large jar across restarts.
    let tmp = dl.dest.with_extension(format!(
        "{}.saturn-part",
        dl.dest.extension().unwrap_or_default().to_string_lossy()
    ));
    crate::instances::reject_links(&tmp).map_err(InstallError::BadData)?;
    let partial = tmp.metadata().map(|m| m.len()).unwrap_or(0);
    let resume = if dl.sha1.is_some() && dl.size.is_some_and(|size| partial < size) {
        partial
    } else {
        0
    };
    let mut request = http.get(url);
    if resume > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={resume}-"));
    }
    let mut resp = request.send().map_err(|source| InstallError::Network {
        url: dl.url.clone(),
        source,
    })?;
    let status = resp.status();
    if !status.is_success() {
        return Err(InstallError::BadData(format!(
            "{} -> HTTP {status}",
            dl.url
        )));
    }
    let resumed = resume > 0 && status == reqwest::StatusCode::PARTIAL_CONTENT;
    if status == reqwest::StatusCode::PARTIAL_CONTENT {
        let expected = format!("bytes {resume}-");
        if !resumed
            || !resp
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|h| h.to_str().ok())
                .is_some_and(|range| range.starts_with(&expected))
        {
            return Err(InstallError::BadData(
                "The download server returned an invalid resume range.".into(),
            ));
        }
    }
    let mut hasher = Sha1::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut count = 0;
    if resumed {
        let mut prefix = std::fs::File::open(&tmp).map_err(|source| InstallError::Io {
            path: tmp.clone(),
            source,
        })?;
        loop {
            let n = prefix
                .read(&mut buffer)
                .map_err(|source| InstallError::Io {
                    path: tmp.clone(),
                    source,
                })?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
            count += n as u64;
        }
        if count != resume {
            return Err(InstallError::BadData(
                "The partial download changed while resuming.".into(),
            ));
        }
        on_bytes(count);
    }
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(resumed)
        .truncate(!resumed)
        .open(&tmp)
        .map_err(|source| InstallError::Io {
            path: tmp.clone(),
            source,
        })?;
    loop {
        let n = resp
            .read(&mut buffer)
            .map_err(|source| InstallError::Stream {
                url: dl.url.clone(),
                source,
            })?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > dl.size.unwrap_or(1024 * 1024 * 1024) {
            return Err(InstallError::BadData(
                "Download exceeded its declared size.".into(),
            ));
        }
        hasher.update(&buffer[..n]);
        std::io::Write::write_all(&mut out, &buffer[..n]).map_err(|source| InstallError::Io {
            path: tmp.clone(),
            source,
        })?;
        on_bytes(n as u64);
    }
    out.sync_all().map_err(|source| InstallError::Io {
        path: tmp.clone(),
        source,
    })?;
    drop(out);
    if dl.size.is_some_and(|size| size != count) {
        return Err(InstallError::BadData(
            "The download is incomplete; retry to resume.".into(),
        ));
    }
    if let Some(want) = dl.sha1.as_deref() {
        let got = hex(&hasher.finalize());
        if got != want {
            let _ = std::fs::remove_file(&tmp);
            return Err(InstallError::Checksum {
                path: dl.dest.clone(),
                expected: want.into(),
                got,
            });
        }
    }
    crate::instances::reject_links(&dl.dest).map_err(InstallError::BadData)?;
    std::fs::rename(&tmp, &dl.dest).map_err(|source| InstallError::Io {
        path: dl.dest.clone(),
        source,
    })?;
    Ok(())
}

/// Fetch the asset objects on a small pool and report as they land.
///
/// Concurrency is the whole point: the total is hundreds of megabytes but the
/// median object is a few kilobytes, so one-at-a-time would spend the install in
/// handshakes. A failure sets the stop flag instead of panicking through the
/// other workers, and the first one reported is the error the caller sees.
fn fetch_assets(
    mc: &MinecraftDir,
    owed: &[AssetRef],
    options: &InstallOptions,
    on: &mut dyn FnMut(&Progress),
) -> Result<(), InstallError> {
    if owed.is_empty() {
        return Ok(());
    }
    let http = Arc::new(client()?);
    let total = owed.len();
    let bytes_total = owed.iter().map(|a| a.size).sum::<u64>();
    let next = Arc::new(AtomicUsize::new(0));
    let done = Arc::new(AtomicUsize::new(0));
    let bytes = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let failures: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let assets_dir = mc.assets_dir();
    let work: Vec<AssetRef> = owed.to_vec();
    let shared = Arc::new(work);

    let mut handles = Vec::new();
    for _ in 0..options.download_workers.clamp(1, 16).min(total) {
        let (http, shared, next, done, bytes, stop, failures, assets_dir) = (
            http.clone(),
            shared.clone(),
            next.clone(),
            done.clone(),
            bytes.clone(),
            stop.clone(),
            failures.clone(),
            assets_dir.clone(),
        );
        handles.push(std::thread::spawn(move || {
            loop {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let index = next.fetch_add(1, Ordering::Relaxed);
                if index >= shared.len() {
                    return;
                }
                let asset = &shared[index];
                let dest = asset.path_in(&assets_dir);
                let dl = Download {
                    kind: Kind::Library,
                    name: asset.hash.clone(),
                    url: asset.url(),
                    dest,
                    sha1: Some(asset.hash.clone()),
                    size: Some(asset.size),
                    present: false,
                };
                // Owns its own handle on the counter, so it does not borrow the
                // worker's captured state while the response is being read.
                let counter = bytes.clone();
                let mut counted = move |n: u64| {
                    counter.fetch_add(n, Ordering::Relaxed);
                };
                if let Err(e) = stream_to(&http, &dl, &mut counted) {
                    failures
                        .lock()
                        .unwrap()
                        .push(format!("{}: {e}", asset.hash));
                    stop.store(true, Ordering::Relaxed);
                    return;
                }
                done.fetch_add(1, Ordering::Relaxed);
            }
        }));
    }

    // Report while the pool works, so a long asset pass is a moving bar and not
    // a frozen window.
    loop {
        let finished = done.load(Ordering::Relaxed);
        on(&Progress {
            stage: Stage::Assets,
            done: finished,
            total,
            bytes_done: bytes.load(Ordering::Relaxed),
            bytes_total,
            current: String::new(),
        });
        if finished >= total
            || stop.load(Ordering::Relaxed)
            || handles.iter().all(std::thread::JoinHandle::is_finished)
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
    for handle in handles {
        if handle.join().is_err() {
            return Err(InstallError::BadData(
                "An asset worker stopped unexpectedly; retry the installation.".into(),
            ));
        }
    }

    let failures = failures.lock().unwrap();
    if let Some(first) = failures.first() {
        return Err(InstallError::BadData(format!(
            "asset download failed: {first}"
        )));
    }
    Ok(())
}

/// Run the install, reporting each stage. `dry_run` fetches only what it must
/// read to describe the plan and writes nothing.
pub fn install_with(
    mc: &MinecraftDir,
    id: &str,
    dry_run: bool,
    on: &mut dyn FnMut(&Progress),
) -> Result<Plan, InstallError> {
    install_with_options(mc, id, dry_run, &InstallOptions::default(), on)
}

pub fn install_with_options(
    mc: &MinecraftDir,
    id: &str,
    dry_run: bool,
    options: &InstallOptions,
    on: &mut dyn FnMut(&Progress),
) -> Result<Plan, InstallError> {
    if !crate::store::is_safe_segment(id) {
        return Err(InstallError::BadData("Invalid version identifier.".into()));
    }
    on(&Progress {
        stage: Stage::Manifest,
        done: 0,
        total: 1,
        bytes_done: 0,
        bytes_total: 0,
        current: id.to_string(),
    });
    let profile_url = profile_url_for(id)?;

    on(&Progress {
        stage: Stage::Profile,
        done: 0,
        total: 1,
        bytes_done: 0,
        bytes_total: 0,
        current: id.to_string(),
    });
    let raw = get_bytes(&profile_url)?;
    let json: Value = serde_json::from_slice(&raw)
        .map_err(|e| InstallError::BadData(format!("{id} profile: {e}")))?;
    if !dry_run {
        let dest = mc.versions_dir().join(id).join(format!("{id}.json"));
        if !dest.is_file() {
            write_verified(&dest, &raw, sha1_of_url(&profile_url).as_deref())?;
        }
    }

    let plan = enumerate(mc, id, &profile_url, &json);

    if dry_run {
        let files_total = plan.downloads.iter().filter(|d| !d.present).count();
        on(&Progress {
            stage: Stage::Done,
            done: files_total,
            total: files_total,
            bytes_done: 0,
            bytes_total: 0,
            current: String::new(),
        });
        return Ok(plan);
    }

    fetch_plan(mc, &plan, on)?;

    // Objects come last and only from the index we just made sure is on disk.
    if let Some(asset_id) = json
        .get("assetIndex")
        .and_then(|i| i.get("id"))
        .and_then(|i| i.as_str())
    {
        fetch_index_assets_with_options(mc, asset_id, options, on)?;
    }

    on(&Progress {
        stage: Stage::Done,
        done: 0,
        total: 0,
        bytes_done: 0,
        bytes_total: 0,
        current: String::new(),
    });
    Ok(plan)
}

/// Fetch every file a plan names. Split out so a loader profile — which comes
/// from a meta API rather than Mojang's manifest, but names libraries in exactly
/// the same shape — can reuse the same verified download path.
pub fn fetch_plan(
    mc: &MinecraftDir,
    plan: &Plan,
    on: &mut dyn FnMut(&Progress),
) -> Result<(), InstallError> {
    for download in &plan.downloads {
        let valid = [mc.versions_dir(), mc.libraries_dir(), mc.assets_dir()]
            .iter()
            .any(|root| {
                download
                    .dest
                    .strip_prefix(root)
                    .is_ok_and(version::safe_library_path)
            });
        if !valid {
            return Err(InstallError::BadData(format!(
                "Unsafe download path: {}",
                download.dest.display()
            )));
        }
    }
    let http = client()?;
    let files_total = plan.downloads.iter().filter(|d| !d.present).count();
    let bytes_total = plan.download_bytes();
    let mut done = 0usize;
    let mut fetched = 0u64;

    // Largest first: the jar is the one file worth showing its own bar for, and
    // doing it before the libraries means a slow mirror is obvious immediately.
    for kind in [
        Kind::ClientJar,
        Kind::VersionJson,
        Kind::AssetIndex,
        Kind::Native,
        Kind::Library,
    ] {
        for dl in plan
            .downloads
            .iter()
            .filter(|d| d.kind == kind && !d.present)
        {
            let stage = stage_for(kind);
            let current = dl.name.clone();
            on(&Progress {
                stage,
                done,
                total: files_total,
                bytes_done: fetched,
                bytes_total,
                current: current.clone(),
            });
            let mut clock = std::time::Instant::now();
            let mut counted = |n: u64| {
                fetched += n;
                if clock.elapsed() >= std::time::Duration::from_millis(100) {
                    on(&Progress {
                        stage,
                        done,
                        total: files_total,
                        bytes_done: fetched,
                        bytes_total,
                        current: current.clone(),
                    });
                    clock = std::time::Instant::now();
                }
            };
            stream_to(&http, dl, &mut counted)?;
            done += 1;
            on(&Progress {
                stage,
                done,
                total: files_total,
                bytes_done: fetched,
                bytes_total,
                current,
            });
        }
    }
    Ok(())
}

/// Fetch the objects an asset index on disk names. Idempotent and resumable, so
/// a profile installed by a loader gets the same treatment as a vanilla one.
pub fn fetch_index_assets(
    mc: &MinecraftDir,
    index_id: &str,
    on: &mut dyn FnMut(&Progress),
) -> Result<(), InstallError> {
    fetch_index_assets_with_options(mc, index_id, &InstallOptions::default(), on)
}

pub fn fetch_index_assets_with_options(
    mc: &MinecraftDir,
    index_id: &str,
    options: &InstallOptions,
    on: &mut dyn FnMut(&Progress),
) -> Result<(), InstallError> {
    if !crate::store::is_safe_segment(index_id) {
        return Err(InstallError::BadData(
            "Invalid asset index identifier.".into(),
        ));
    }
    let path = mc
        .assets_dir()
        .join("indexes")
        .join(format!("{index_id}.json"));
    let text = std::fs::read_to_string(&path).map_err(|e| InstallError::Io {
        path: path.clone(),
        source: e,
    })?;
    let json: Value = serde_json::from_str(&text)
        .map_err(|e| InstallError::BadData(format!("{index_id} asset index: {e}")))?;
    let assets_dir = mc.assets_dir();
    let owed: Vec<AssetRef> = assets_in(&json)
        .into_iter()
        .filter(|a| {
            let dest = a.path_in(&assets_dir);
            !dest.is_file() || dest.metadata().map(|m| m.len() != a.size).unwrap_or(true)
        })
        .collect();
    if !owed.is_empty() {
        fetch_assets(mc, &owed, options, on)?;
    }
    materialize_legacy_assets(mc, index_id, &json)
}

fn materialize_legacy_assets(
    mc: &MinecraftDir,
    index_id: &str,
    index: &Value,
) -> Result<(), InstallError> {
    let virtual_index = index["virtual"].as_bool() == Some(true);
    let mapped = index["map_to_resources"].as_bool() == Some(true);
    if !virtual_index && !mapped {
        return Ok(());
    }
    let Some(objects) = index["objects"].as_object() else {
        return Ok(());
    };
    let root = mc.assets_dir().join("virtual").join(index_id);
    for (name, entry) in objects {
        let relative = Path::new(name);
        if !version::safe_library_path(relative) {
            return Err(InstallError::BadData("Unsafe legacy asset path.".into()));
        }
        let hash = entry["hash"].as_str().unwrap_or_default();
        if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(InstallError::BadData("Invalid legacy asset hash.".into()));
        }
        let source = mc.assets_dir().join("objects").join(&hash[..2]).join(hash);
        let dest = root.join(relative);
        crate::instances::reject_links(&dest).map_err(InstallError::BadData)?;
        if !dest.is_file() {
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|source| InstallError::Io {
                    path: parent.into(),
                    source,
                })?;
            }
            std::fs::hard_link(&source, &dest)
                .or_else(|_| std::fs::copy(&source, &dest).map(|_| ()))
                .map_err(|source| InstallError::Io {
                    path: dest.clone(),
                    source,
                })?;
        }
    }
    Ok(())
}

fn stage_for(kind: Kind) -> Stage {
    match kind {
        Kind::ClientJar => Stage::ClientJar,
        Kind::AssetIndex => Stage::AssetIndex,
        _ => Stage::Libraries,
    }
}

/// The CLI's install: same work, progress printed as lines.
pub fn install(mc: &MinecraftDir, id: &str, dry_run: bool) -> Result<Plan, InstallError> {
    let plan = install_with(mc, id, dry_run, &mut |p| {
        if dry_run || p.stage == Stage::Done || p.stage == Stage::Manifest {
            return;
        }
        println!(
            "  -> {} {}/{} [{} of {}]",
            p.stage.label(),
            p.done,
            p.total,
            human(p.bytes_done),
            human(p.bytes_total)
        );
    })?;
    report_plan(&plan, dry_run);
    Ok(plan)
}

fn step(label: String, bytes: u64) {
    println!("  -> {label}  [{}]", human(bytes));
}

fn report_plan(plan: &Plan, dry_run: bool) {
    let verb = if dry_run {
        "would download"
    } else {
        "downloaded"
    };
    println!(
        "\nVersion {} — {} files, {} to fetch, assets {} ({} files owed).",
        plan.version,
        plan.downloads.len(),
        human(plan.download_bytes()),
        human(plan.asset_objects_bytes),
        plan.asset_objects_files,
    );

    let mut shown = 0usize;
    for dl in &plan.downloads {
        let tag = if dl.present { "cached" } else { "fetch" };
        // On a full run the cached files are noise; on a dry run list them so the
        // byte total is traceable.
        if !dry_run && dl.present {
            continue;
        }
        let size = dl.size.map(human).unwrap_or_else(|| "?".into());
        println!(
            "  [{tag:>7}] {:<11} {:>10}  {}",
            dl.kind.label(),
            size,
            dl.name
        );
        if dry_run && !dl.present {
            println!("          from {}", dl.url);
        }
        shown += 1;
        if shown > 60 {
            println!("  ... ({} more files)", plan.downloads.len() - shown);
            break;
        }
    }
    let _ = verb;
    let _ = step;
}

/// A compact human byte count, MiB-style, used across the install and CLI.
pub fn human(bytes: u64) -> String {
    const KB: u64 = 1024;
    if bytes >= 1024 * KB {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * KB as f64))
    } else if bytes >= KB {
        format!("{:.1} KiB", bytes as f64 / KB as f64)
    } else {
        format!("{bytes} B")
    }
}

/// A human line about whether a version can start and what is holding it back —
/// shared by `saturn doctor` and available to the GUI.
pub fn summarize(r: &Readiness) -> String {
    if r.native_ready {
        // Prepared files are matched by folder, not by content: the engine's own
        // `attributes.json` records a numeric data version with no table back to
        // a Minecraft id, so "present" is all this can honestly claim.
        return format!(
            "{} is launchable with Java; prepared engine files are present for this profile.",
            r.version
        );
    }
    if r.java_ready {
        return format!(
            "{} is installed and launchable with Java; the native engine still needs prepared files.",
            r.version
        );
    }
    let mut bits = Vec::new();
    if !r.profile_json {
        bits.push("version profile".to_string());
    }
    if !r.client_jar {
        bits.push("client jar".to_string());
    }
    if r.libraries_missing > 0 || r.natives_missing > 0 {
        bits.push(format!(
            "{} libraries + {} natives",
            r.libraries_missing, r.natives_missing
        ));
    }
    if !r.asset_index_present {
        bits.push(format!("asset index {}", r.asset_index_id));
    } else if !r.assets_present {
        bits.push("asset objects".to_string());
    }
    let action = if r.needs_download {
        "Every gap is a file Mojang publishes; install closes them."
    } else {
        "Something is missing that a download does not cover — check the paths."
    };
    format!(
        "{} is not ready. Missing: {}. {}",
        r.version,
        bits.join("; "),
        action
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ground truth, not derived from the code under test.
    const HELLO_SHA1: &str = "aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d"; // sha1("hello")

    fn scratch(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("saturn-install-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn sha1_of_a_known_file() {
        let dir = scratch("sha1");
        let f = dir.join("hello");
        std::fs::write(&f, b"hello").unwrap();
        assert_eq!(sha1_hex(&f).as_deref(), Some(HELLO_SHA1));
        assert!(file_verified(&f, Some(HELLO_SHA1)));
        assert!(!file_verified(
            &f,
            Some("0000000000000000000000000000000000000000")
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_hash_makes_write_verified_refuse_corrupt_bytes() {
        let dir = scratch("verify");
        let dest = dir.join("lib").join("a.jar");
        // Wrong bytes against the declared SHA-1 must fail before the rename.
        assert!(matches!(
            write_verified(&dest, b"not hello", Some(HELLO_SHA1)),
            Err(InstallError::Checksum { .. })
        ));
        assert!(!dest.exists());
        // The right bytes land atomically.
        write_verified(&dest, b"hello", Some(HELLO_SHA1)).unwrap();
        assert!(file_verified(&dest, Some(HELLO_SHA1)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn profile_sha1_is_read_off_the_manifest_url() {
        assert_eq!(
            sha1_of_url("https://piston-meta.mojang.com/v1/packages/1e4e4a68dece1c0f51b8f93b45da8fe8da51bcd3/34.json").as_deref(),
            Some("1e4e4a68dece1c0f51b8f93b45da8fe8da51bcd3")
        );
        assert_eq!(sha1_of_url("https://example.com/plain.json"), None);
    }

    /// A synthetic profile: one allowed library, one foreign-OS library, one
    /// native classifier, a client jar and an asset index.
    fn profile_json(mc_sha1: &str) -> Value {
        serde_json::json!({
            "id": "t1",
            "mainClass": "x.Main",
            "type": "release",
            "assetIndex": {
                "id": "17", "sha1": "indexsha", "size": 100, "totalSize": 5000000,
                "url": "https://piston-meta.mojang.com/v1/packages/deadbeefdeadbeefdeadbeefdeadbeefdeadbeef/17.json"
            },
            "downloads": {
                "client": { "sha1": "jarsha", "size": 41000000, "url": "https://piston-data.mojang.com/v1/objects/jarsha/client.jar" }
            },
            "libraries": [
                { "name": "com.mojang:good:1.0",
                  "downloads": { "artifact": { "path": "com/mojang/good/1.0/good-1.0.jar", "sha1": mc_sha1, "size": 5, "url": "https://libraries.example/good.jar" } } },
                { "name": "com.mojang:onlymac:1.0",
                  "rules": [ { "action": "allow", "os": { "name": "osx" } } ],
                  "downloads": { "artifact": { "path": "x.jar", "sha1": "z", "size": 9, "url": "https://x" } } },
                { "name": "org.lwjgl:lwjgl:3.0",
                  "natives": { "windows": "natives-windows" },
                  "downloads": {
                    "artifact": { "path": "lwjgl.jar", "sha1": "a", "size": 1, "url": "https://lw/artifact.jar" },
                    "classifiers": { "natives-windows": { "path": "lw-natives.jar", "sha1": "b", "size": 2, "url": "https://lw/native.jar" } }
                  } }
            ]
        })
    }

    #[test]
    fn enumerate_filters_by_rules_and_tags_present() {
        let mc_dir = scratch("enum");
        let mc = MinecraftDir::new(&mc_dir);
        // Pre-write the good library with content whose SHA-1 matches so it counts
        // as present; everything else is missing.
        let good = mc.libraries_dir().join("com/mojang/good/1.0/good-1.0.jar");
        std::fs::create_dir_all(good.parent().unwrap()).unwrap();
        std::fs::write(&good, b"hello").unwrap();

        let plan = enumerate(
            &mc,
            "t1",
            "https://meta/versions/t1/t1.json",
            &profile_json(HELLO_SHA1),
        );

        // The macOS-only library is dropped on this host.
        assert!(!plan.downloads.iter().any(|d| d.name.contains("onlymac")));
        // A native jar is enumerated for the current OS.
        assert!(plan.downloads.iter().any(|d| d.kind == Kind::Native));
        // The jar is present because its SHA-1 matches on disk.
        let good_dl = plan
            .downloads
            .iter()
            .find(|d| d.kind == Kind::Library && d.name == "com.mojang:good:1.0")
            .unwrap();
        assert!(good_dl.present, "verified library should be marked present");
        // The client jar is absent, so it is owed like any other file.
        let jar = plan
            .downloads
            .iter()
            .find(|d| d.kind == Kind::ClientJar)
            .unwrap();
        assert!(!jar.present);
        assert_eq!(jar.fetch_bytes(), 41_000_000);
        assert_eq!(plan.asset_objects_bytes, 5000000);

        let _ = std::fs::remove_dir_all(&mc_dir);
    }

    #[test]
    fn a_dry_run_owes_every_file_it_does_not_have() {
        let mc_dir = scratch("dry");
        let mc = MinecraftDir::new(&mc_dir);
        let plan = enumerate(
            &mc,
            "t1",
            "https://meta/versions/t1/t1.json",
            &profile_json("nope"),
        );
        // Nothing present, so every file is owed.
        let owed = plan.download_bytes();
        // jar + good(5) + lwjgl artifact(1) + native(2) + index(100); the profile
        // JSON has no recorded size, so it contributes nothing to the byte count.
        assert_eq!(owed, 41_000_000 + 5 + 1 + 2 + 100);
        // json + jar + good + lwjgl artifact + index, plus one native classifier
        // on a Windows host (the profile only declares a windows native).
        assert_eq!(
            plan.missing_count(),
            if cfg!(target_os = "windows") { 6 } else { 5 }
        );
        // Assets are counted apart from the files, because they are counted apart
        // from the fetch loop too.
        assert_eq!(plan.total_bytes(), owed + 5_000_000);
        let _ = std::fs::remove_dir_all(&mc_dir);
    }

    #[test]
    fn readiness_marks_a_fully_installed_version_ready() {
        let mc_dir = scratch("ready");
        let mc = MinecraftDir::new(&mc_dir);
        let vdir = mc.versions_dir().join("t1");
        std::fs::create_dir_all(&vdir).unwrap();
        // A launchable profile: jar + every library resolve expects present.
        std::fs::write(
            vdir.join("t1.json"),
            serde_json::to_vec(&profile_json(HELLO_SHA1)).unwrap(),
        )
        .unwrap();
        std::fs::write(vdir.join("t1.jar"), b"game").unwrap();
        std::fs::create_dir_all(mc.libraries_dir()).unwrap();
        // The good library (SHA-1 checked) plus the LWJGL artifact and its native
        // classifier jar, which `resolve` wants on disk even though readiness does
        // not hash them.
        let lib = mc.libraries_dir().join("com/mojang/good/1.0/good-1.0.jar");
        std::fs::create_dir_all(lib.parent().unwrap()).unwrap();
        std::fs::write(&lib, b"hello").unwrap();
        std::fs::write(mc.libraries_dir().join("lwjgl.jar"), b"lw").unwrap();
        std::fs::write(mc.libraries_dir().join("lw-natives.jar"), b"n").unwrap();
        std::fs::create_dir_all(mc.assets_dir().join("indexes")).unwrap();
        std::fs::write(mc.assets_dir().join("indexes/17.json"), b"{}").unwrap();
        let obj = mc.assets_dir().join("objects/aa/aabb");
        std::fs::create_dir_all(obj.parent().unwrap()).unwrap();
        std::fs::write(&obj, b"x").unwrap();
        let prepared = scratch("prepared");

        let r = readiness(&mc, "t1", Some(&prepared));
        assert!(r.client_jar);
        assert!(r.asset_index_present);
        assert!(r.assets_present);
        assert!(r.prepared);
        assert!(!r.needs_download);
        assert!(r.java_ready, "should be ready, missing = {:?}", r.missing);
        assert!(r.native_ready);

        // Lose the jar: the version is no longer launchable and the gap is one an
        // install closes.
        std::fs::remove_file(vdir.join("t1.jar")).unwrap();
        let r2 = readiness(&mc, "t1", Some(&prepared));
        assert!(!r2.client_jar);
        assert!(r2.needs_download);
        assert!(!r2.java_ready);

        let _ = std::fs::remove_dir_all(&mc_dir);
        let _ = std::fs::remove_dir_all(&prepared);
    }

    #[test]
    fn an_absent_prepared_folder_still_leaves_java_ready() {
        // The native engine needs prepared files; a JVM does not, and conflating
        // the two made a perfectly launchable version look broken.
        let mc_dir = scratch("javaready");
        let mc = MinecraftDir::new(&mc_dir);
        let vdir = mc.versions_dir().join("t1");
        std::fs::create_dir_all(&vdir).unwrap();
        std::fs::write(
            vdir.join("t1.json"),
            serde_json::to_vec(&profile_json(HELLO_SHA1)).unwrap(),
        )
        .unwrap();
        std::fs::write(vdir.join("t1.jar"), b"game").unwrap();
        std::fs::create_dir_all(mc.libraries_dir()).unwrap();
        let lib = mc.libraries_dir().join("com/mojang/good/1.0/good-1.0.jar");
        std::fs::create_dir_all(lib.parent().unwrap()).unwrap();
        std::fs::write(&lib, b"hello").unwrap();
        std::fs::write(mc.libraries_dir().join("lwjgl.jar"), b"lw").unwrap();
        std::fs::write(mc.libraries_dir().join("lw-natives.jar"), b"n").unwrap();
        std::fs::create_dir_all(mc.assets_dir().join("indexes")).unwrap();
        std::fs::write(mc.assets_dir().join("indexes/17.json"), b"{}").unwrap();
        let obj = mc.assets_dir().join("objects/aa/aabb");
        std::fs::create_dir_all(obj.parent().unwrap()).unwrap();
        std::fs::write(&obj, b"x").unwrap();

        let r = readiness(&mc, "t1", None);
        assert!(r.java_ready, "missing = {:?}", r.missing);
        assert!(!r.native_ready);
        assert!(summarize(&r).contains("Java"));
        let _ = std::fs::remove_dir_all(&mc_dir);
    }

    #[test]
    fn unknown_version_reports_nothing_installed() {
        let mc_dir = scratch("empty");
        let mc = MinecraftDir::new(&mc_dir);
        let r = readiness(&mc, "does-not-exist", None);
        assert!(!r.profile_json);
        assert!(!r.client_jar);
        assert!(r.needs_download);
        assert!(summarize(&r).contains("not ready"));
        let _ = std::fs::remove_dir_all(&mc_dir);
    }

    #[test]
    fn asset_objects_are_enumerated_and_the_path_split_is_mojangs() {
        let index: serde_json::Value = serde_json::from_str(
            r#"{"virtual":false,"objects":{
                  "a":  {"hash":"aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d","size":5},
                  "b":  {"hash":"bb","size":2},
                  "bad":{"hash":"zz","size":1},
                  "noc":{"size":1}
               }}"#,
        )
        .unwrap();
        let assets = assets_in(&index);
        // The non-hex hash and the entry with no hash are skipped rather than
        // trusted to be fetchable.
        assert_eq!(assets.len(), 1);
        assert_eq!(
            assets[0].path_in(Path::new("/as")),
            PathBuf::from("/as/objects/aa/aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d")
        );
        assert_eq!(
            assets[0].url(),
            "https://resources.download.minecraft.net/aa/aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d"
        );

        let virtual_index = serde_json::json!({"virtual":true,"objects":{"a":{"hash":HELLO_SHA1,"size":5},"b":{"hash":HELLO_SHA1,"size":5}}});
        assert_eq!(assets_in(&virtual_index).len(), 1);
    }

    #[test]
    fn human_formats_byte_scales() {
        assert_eq!(human(512), "512 B");
        assert_eq!(human(2048), "2.0 KiB");
        assert_eq!(human(41_483_720), "39.6 MiB");
    }

    #[test]
    fn progress_tracks_large_file_bytes_before_file_completion() {
        let mut progress = Progress {
            stage: Stage::ClientJar,
            done: 0,
            total: 1,
            bytes_done: 50,
            bytes_total: 100,
            current: String::new(),
        };
        assert_eq!(progress.fraction(), 0.5);
        progress.bytes_total = 0;
        assert_eq!(progress.fraction(), 0.0);
        progress.stage = Stage::Done;
        assert_eq!(progress.fraction(), 1.0);
    }

    #[test]
    fn maven_only_loader_libraries_are_not_skipped() {
        let mc = MinecraftDir::new("missing-install-fixture");
        let plan = enumerate(
            &mc,
            "fabric",
            "",
            &serde_json::json!({"libraries":[{"name":"net.fabricmc:fabric-loader:0.16.9","url":"https://maven.fabricmc.net/"}]}),
        );
        assert!(
            plan.downloads
                .iter()
                .any(|file| file.name == "net.fabricmc:fabric-loader:0.16.9"
                    && file.url.ends_with("fabric-loader-0.16.9.jar"))
        );
    }
}

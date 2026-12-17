//! One-click Saturn runtime setup, separate from the player's profiles and worlds.
//! The launcher carries our native client and original preparation sources. Game
//! inputs are reused locally or fetched from their pinned official manifests.

use crate::{Config, MinecraftDir, Store, install, native};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};

const BUNDLE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/saturn-runtime.zip"));
const BUNDLE_HASH: &str = env!("SATURN_BUNDLE_SHA256");
pub const BUNDLED_MINECRAFT: &str = env!("SATURN_BUNDLE_MINECRAFT");
const JAVA_INDEX: &str = "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";

#[derive(Clone, Debug)]
pub struct Progress {
    pub title: String,
    pub detail: String,
    pub fraction: Option<f32>,
}

fn report(on: &mut dyn FnMut(Progress), title: &str, detail: impl Into<String>, fraction: Option<f32>) {
    on(Progress { title: title.into(), detail: detail.into(), fraction });
}

#[derive(Clone, Debug)]
pub struct Runtime {
    pub client: PathBuf,
    pub resources: PathBuf,
    pub api: native::LaunchApi,
}

#[derive(Clone, Debug, Default)]
pub struct Survey {
    pub client: Option<PathBuf>,
    pub resources: Option<PathBuf>,
    pub api: Option<native::LaunchApi>,
    pub problem: Option<String>,
    pub resources_ready: bool,
    /// The saved runtime came from the bundle this launcher carries. False
    /// after a launcher update (or on a config written before bundle ids),
    /// even when an older client is still found and probes successfully.
    pub bundle_current: bool,
}

fn client_name() -> &'static str {
    if cfg!(windows) { "saturn-client.exe" } else { "saturn-client" }
}

/// Identifies the runtime this launcher ships. Saved in the config so a new
/// launcher can tell that the client it finds is from an older build.
pub fn bundle_id() -> &'static str {
    &BUNDLE_HASH[..16]
}

pub fn bundle_root(store: &Store) -> PathBuf {
    store.root().join("runtime").join(format!("saturn-{}", bundle_id()))
}

fn prepared_destination(store: &Store, version: &str) -> PathBuf {
    store.root().join("runtime/resources").join(format!(
        "{version}-{}-{}", saturn_prepare::OUTPUT_VERSION, &BUNDLE_HASH[..12]
    ))
}

fn push_unique(paths: &mut Vec<PathBuf>, path: PathBuf) {
    if !path.as_os_str().is_empty() && !paths.contains(&path) {
        paths.push(path);
    }
}

/// Named application locations only: no recursive scan of home or personal files.
pub fn discovery_roots(cfg: &Config, store: &Store) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(client) = &cfg.client {
        if let Some(parent) = client.parent() {
            for ancestor in parent.ancestors().take(4) {
                push_unique(&mut roots, ancestor.to_path_buf());
            }
        }
    }
    push_unique(&mut roots, bundle_root(store));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            for ancestor in parent.ancestors().take(4) {
                push_unique(&mut roots, ancestor.to_path_buf());
            }
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        push_unique(&mut roots, PathBuf::from(local).join("Programs/Saturn"));
    }
    if let Some(parent) = Config::file().parent() {
        push_unique(&mut roots, parent.to_path_buf());
    }
    if let Ok(cwd) = std::env::current_dir() {
        push_unique(&mut roots, cwd);
    }
    // A checkout is an optional local source, never required on another machine.
    push_unique(&mut roots, PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
    let bases = roots.clone();
    for base in bases {
        push_unique(&mut roots, base.join("saturn"));
        push_unique(&mut roots, base.join("SaturnLauncher"));
    }
    roots
}

fn read_json(path: &Path) -> Option<Value> {
    if path.metadata().ok()?.len() > 8 * 1024 * 1024 { return None; }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn configured_paths(roots: &[PathBuf], key: &str) -> Vec<PathBuf> {
    roots.iter().filter_map(|root| {
        let value = read_json(&root.join("launcher.json"))?;
        let path = PathBuf::from(value.get(key)?.as_str()?);
        (!path.as_os_str().is_empty()).then(|| {
            if path.is_absolute() { path } else { root.join(path) }
        })
    }).collect()
}

fn client_candidates(cfg: &Config, roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut paths: Vec<_> = cfg.client.iter().cloned().collect();
    for root in roots {
        push_unique(&mut paths, root.join(client_name()));
        for profile in ["release", "fast", "debug"] {
            push_unique(&mut paths, root.join("target").join(profile).join(client_name()));
        }
    }
    for path in configured_paths(roots, "client") { push_unique(&mut paths, path); }
    paths
}

fn resource_candidates(cfg: &Config, store: &Store, roots: &[PathBuf], version: &str) -> Vec<PathBuf> {
    let mut paths: Vec<_> = cfg.resources.iter().cloned().collect();
    push_unique(&mut paths, prepared_destination(store, version));
    for path in configured_paths(roots, "resources") { push_unique(&mut paths, path); }
    for root in roots {
        for path in [
            root.join("resources"),
            root.join(format!("prepared-{version}")),
            root.join(format!(".local/prepared-{version}")),
            root.join(".local/saturn-client").join(version),
        ] { push_unique(&mut paths, path); }
    }
    paths
}

/// A folder existing is not enough: require a matching manifest and engine inputs.
/// Legacy, working resources need not carry the newer preparer's optional stamp.
pub fn resources_ready(path: &Path, version: &str) -> bool {
    let Some(manifest) = read_json(&path.join("saturn-resources.json")) else { return false; };
    if manifest["schema"].as_i64() != Some(saturn_prepare::SCHEMA)
        || manifest["minecraft"].as_str() != Some(version) { return false; }
    path.join("assets/minecraft").is_dir()
        && ["facts.json", "model-states.json", "block-tags.json", "items.json", "registries.json", "cached-collision.nbt"]
            .iter().all(|name| path.join(name).metadata().is_ok_and(|m| m.is_file() && m.len() > 0))
}

pub fn survey(cfg: &Config, store: &Store) -> Survey {
    survey_with(cfg, store, &discovery_roots(cfg, store), &|path| {
        native::probe_launch_api(path).map_err(|e| e.to_string())
    })
}

fn survey_with(
    cfg: &Config, store: &Store, roots: &[PathBuf],
    probe: &dyn Fn(&Path) -> Result<native::LaunchApi, String>,
) -> Survey {
    let mut result = Survey {
        bundle_current: cfg.runtime == bundle_id(),
        ..Survey::default()
    };
    for client in client_candidates(cfg, roots).into_iter().filter(|path| path.is_file()) {
        match probe(&client) {
            Ok(api) if crate::store::is_safe_segment(&api.minecraft_version) => {
                result.client = Some(client);
                result.resources = resource_candidates(cfg, store, roots, &api.minecraft_version)
                    .into_iter().find(|path| resources_ready(path, &api.minecraft_version));
                result.resources_ready = result.resources.is_some();
                result.problem = (!result.resources_ready)
                    .then(|| "Game resources are missing or incomplete. Set up Saturn to prepare them automatically.".into());
                result.api = Some(api);
                return result;
            }
            Ok(_) => result.problem = Some("The native client returned an invalid Minecraft version.".into()),
            Err(error) => result.problem = Some(error),
        }
    }
    result
}

#[derive(Deserialize)]
struct BundleManifest {
    schema: u32,
    minecraft: String,
    client: Option<String>,
    files: BTreeMap<String, BundleFile>,
}
#[derive(Deserialize)]
struct BundleFile { sha256: String, size: u64 }

fn safe_relative(name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || name.contains('\\') || name.contains(':') || name.chars().any(char::is_control) {
        return Err(format!("Unsafe runtime path: {name}"));
    }
    let path = PathBuf::from(name);
    if !path.components().all(|c| match c {
        Component::Normal(value) => value.to_str().is_some_and(|part| {
            let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
            let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT"))
                    && matches!(stem.as_bytes()[3], b'1'..=b'9'));
            !part.is_empty() && part.len() <= 255 && !part.ends_with(['.', ' '])
                && !part.chars().any(|c| c.is_control() || "<>:\"|?*".contains(c)) && !device
        }),
        _ => false,
    }) { return Err(format!("Unsafe runtime path: {name}")); }
    Ok(path)
}

fn sha256_file(path: &Path) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let mut hash = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let n = file.read(&mut buffer).ok()?;
        if n == 0 { break; }
        hash.update(&buffer[..n]);
    }
    Some(format!("{:x}", hash.finalize()))
}

/// Verify before publishing. Each bundle has its own directory, so installing it
/// cannot overwrite a different runtime, config, or profile. Interrupted runs resume.
fn unpack_bundle(bytes: &[u8], root: &Path, on: &mut dyn FnMut(Progress)) -> Result<BundleManifest, String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let manifest: BundleManifest = {
        let entry = archive.by_name("saturn-bundle.json").map_err(|e| e.to_string())?;
        if entry.size() > 2 * 1024 * 1024 { return Err("Runtime manifest is too large.".into()); }
        serde_json::from_reader(entry).map_err(|e| format!("Runtime manifest: {e}"))?
    };
    if manifest.schema != 1 || !crate::store::is_safe_segment(&manifest.minecraft) {
        return Err("Unsupported runtime bundle.".into());
    }
    let mut seen = BTreeSet::new();
    for i in 0..archive.len() {
        let file = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = file.name();
        safe_relative(name)?;
        if !seen.insert(name.to_string()) || (name != "saturn-bundle.json" && !manifest.files.contains_key(name)) {
            return Err("Unexpected or duplicate runtime archive entry.".into());
        }
        if file.unix_mode().is_some_and(|mode| mode & 0o170000 == 0o120000) {
            return Err("Runtime archive must not contain links.".into());
        }
    }
    for (i, (name, expected)) in manifest.files.iter().enumerate() {
        let relative = safe_relative(name)?;
        let path = root.join(relative);
        crate::instances::reject_links(&path)?;
        if expected.size > 256 * 1024 * 1024 || expected.sha256.len() != 64 {
            return Err("Invalid runtime file size or checksum.".into());
        }
        if path.metadata().is_ok_and(|m| m.len() == expected.size)
            && sha256_file(&path).as_deref() == Some(expected.sha256.as_str()) { continue; }
        report(on, "Installing Saturn runtime", name, Some(i as f32 / manifest.files.len().max(1) as f32));
        let mut entry = archive.by_name(name).map_err(|e| e.to_string())?;
        if entry.size() != expected.size { return Err(format!("Incomplete runtime file: {name}")); }
        let mut data = Vec::new();
        (&mut entry).take(expected.size + 1).read_to_end(&mut data).map_err(|e| e.to_string())?;
        if data.len() as u64 != expected.size || format!("{:x}", Sha256::digest(&data)) != expected.sha256 {
            return Err(format!("Runtime checksum failed: {name}"));
        }
        crate::config::write_bytes_atomic(&path, &data)?;
        #[cfg(unix)]
        if manifest.client.as_deref() == Some(name.as_str()) {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        }
    }
    if let Some(client) = &manifest.client {
        safe_relative(client)?;
        if !manifest.files.contains_key(client) { return Err("Client is absent from the runtime bundle.".into()); }
    }
    Ok(manifest)
}

pub fn setup(cfg: &Config, store: &Store, on: &mut dyn FnMut(Progress)) -> Result<Runtime, String> {
    setup_in(cfg, store, &discovery_roots(cfg, store), on)
}

fn setup_in(cfg: &Config, store: &Store, roots: &[PathBuf], on: &mut dyn FnMut(Progress)) -> Result<Runtime, String> {
    report(on, "Setting up Saturn", "Installing the client this launcher ships", None);
    // Always use the bundled client. An older client found on the machine may
    // probe fine but lack the fixes in this launcher; reusing it is how an
    // update kept launching the previous game build. The bundle lives in its
    // own hash-named folder, so this cannot overwrite another runtime.
    let root = bundle_root(store);
    let manifest = unpack_bundle(BUNDLE, &root, on)?;
    let client = root.join(manifest.client.as_deref().ok_or(
        "This launcher build does not contain a Saturn runtime. Use the complete Saturn launcher build."
    )?);
    let api = native::probe_launch_api(&client).map_err(|e| format!("Saturn runtime check failed: {e}"))?;
    if api.minecraft_version != manifest.minecraft {
        return Err("The packaged client and preparation files target different game versions.".into());
    }
    let resources = resource_candidates(cfg, store, roots, &api.minecraft_version)
        .into_iter().find(|path| resources_ready(path, &api.minecraft_version));
    let resources = match resources {
        Some(path) => path,
        None => prepare_resources(cfg, store, roots, &root, &api.minecraft_version, on)?,
    };
    if !resources_ready(&resources, &api.minecraft_version) {
        return Err("Preparation did not produce complete matching Saturn resources. Retry setup; finished downloads are kept.".into());
    }
    report(on, "Saturn is ready", "Client and game resources verified", Some(1.0));
    Ok(Runtime { client, resources, api })
}

#[derive(Deserialize)]
struct Pins {
    version: String,
    manifest_sha1: String,
    #[serde(default)] accepted_manifest_sha1: Vec<String>,
    client_sha1: String,
    server_sha1: String,
    java_major: i64,
}

fn pins(root: &Path) -> Result<Pins, String> {
    let value = read_json(&root.join("research-lock.json")).ok_or("Missing preparation pins.")?;
    let pins: Pins = serde_json::from_value(value["minecraft"].clone()).map_err(|e| e.to_string())?;
    if !crate::store::is_safe_segment(&pins.version)
        || [&pins.manifest_sha1, &pins.client_sha1, &pins.server_sha1].iter().any(|s| !valid_sha1(s)) {
        return Err("Invalid preparation pins.".into());
    }
    Ok(pins)
}

fn valid_sha1(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|c| c.is_ascii_hexdigit())
}

fn official_url(value: &str) -> bool {
    reqwest::Url::parse(value).is_ok_and(|url| {
        url.scheme() == "https" && url.username().is_empty() && url.password().is_none()
            && url.port().is_none() && matches!(url.host_str(),
                Some("piston-meta.mojang.com" | "piston-data.mojang.com" | "launcher.mojang.com"
                    | "launchermeta.mojang.com" | "libraries.minecraft.net" | "resources.download.minecraft.net"))
    })
}

fn http() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder().user_agent("saturn-launcher/setup")
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(300))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 || !official_url(attempt.url().as_str()) {
                attempt.error("Refused an unexpected setup download redirect")
            } else { attempt.follow() }
        })).build().map_err(|e| e.to_string())
}

fn fetch_json_bytes(http: &reqwest::blocking::Client, url: &str) -> Result<Vec<u8>, String> {
    if !official_url(url) { return Err("Setup downloads require an official HTTPS source.".into()); }
    let response = http.get(url).send().and_then(|r| r.error_for_status()).map_err(|e| format!("Download failed: {e}. Retry setup when connected."))?;
    let mut bytes = Vec::new();
    response.take(32 * 1024 * 1024 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > 32 * 1024 * 1024 { return Err("Setup metadata is too large.".into()); }
    Ok(bytes)
}

fn matches_profile(bytes: &[u8], pins: &Pins) -> bool {
    use sha1::Sha1;
    let hash = format!("{:x}", Sha1::digest(bytes));
    if hash != pins.manifest_sha1 && !pins.accepted_manifest_sha1.contains(&hash) { return false; }
    serde_json::from_slice::<Value>(bytes).is_ok_and(|v| {
        v["id"].as_str() == Some(&pins.version)
            && v["downloads"]["client"]["sha1"].as_str() == Some(&pins.client_sha1)
            && v["downloads"]["server"]["sha1"].as_str() == Some(&pins.server_sha1)
    })
}

fn checked_download(
    http: &reqwest::blocking::Client, source: &Value, path: &Path,
    expected: Option<&str>, title: &str, on: &mut dyn FnMut(Progress),
) -> Result<(), String> {
    let url = source["url"].as_str().ok_or("Download has no URL.")?;
    let sha1 = source["sha1"].as_str().filter(|s| valid_sha1(s)).ok_or("Download has no valid checksum.")?;
    let size = source["size"].as_u64().ok_or("Download has no size.")?;
    if !official_url(url) || expected.is_some_and(|want| want != sha1) {
        return Err("Download does not match the pinned official source.".into());
    }
    if install::file_verified(path, Some(sha1)) { return Ok(()); }
    let mut done = 0_u64;
    let download = install::Download {
        kind: install::Kind::Library, name: title.into(), url: url.into(), dest: path.into(),
        sha1: Some(sha1.into()), size: Some(size), present: false,
    };
    install::stream_to(http, &download, &mut |bytes| {
        done = done.saturating_add(bytes);
        report(on, title, format!("{} / {}", install::human(done), install::human(size)),
            Some(done as f32 / size.max(1) as f32));
    }).map_err(|e| format!("{e}. Retry setup to resume."))
}

fn prepare_resources(cfg: &Config, store: &Store, roots: &[PathBuf], root: &Path, version: &str, on: &mut dyn FnMut(Progress)) -> Result<PathBuf, String> {
    let pins = pins(root)?;
    if pins.version != version { return Err("Preparation version does not match the client.".into()); }
    report(on, "Preparing Saturn", "Finding verified Minecraft files", None);
    let mut sources = Vec::new();
    if let Some(path) = &cfg.game_dir { sources.push(MinecraftDir::new(path)); }
    if let Some(mc) = MinecraftDir::detect() { sources.push(mc); }
    sources.push(store.minecraft());
    // An earlier preparation already imported verified jars and libraries.
    for candidate in roots {
        let imported = candidate.join(".local/minecraft").join(version);
        sources.push(MinecraftDir::store(imported.clone(), imported.join("libraries/client"), store.assets()));
    }
    let mut profiles: Vec<PathBuf> = sources.iter().map(|mc| mc.versions_dir().join(version).join(format!("{version}.json"))).collect();
    profiles.extend(roots.iter().map(|candidate| candidate.join(".local/minecraft").join(version).join("manifest.json")));
    let cached = profiles.iter().find_map(|path| fs::read(path).ok().filter(|bytes| matches_profile(bytes, &pins)));
    let http = http()?;
    let raw = match cached {
        Some(bytes) => bytes,
        None => {
            report(on, "Downloading Minecraft metadata", version, None);
            let url = format!("https://piston-meta.mojang.com/v1/packages/{}/{version}.json", pins.manifest_sha1);
            let bytes = fetch_json_bytes(&http, &url)?;
            if !matches_profile(&bytes, &pins) { return Err("Minecraft metadata failed its pinned checksum.".into()); }
            bytes
        }
    };
    let profile: Value = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    // Downloads never change the external install or a world's folder.
    let mc = MinecraftDir::store(store.versions(), store.root().join("cache/libraries"), store.root().join("cache/assets"));
    let profile_path = mc.versions_dir().join(version).join(format!("{version}.json"));
    crate::config::write_bytes_atomic(&profile_path, &raw)?;
    let profile_url = format!("https://piston-meta.mojang.com/v1/packages/{}/{version}.json", pins.manifest_sha1);
    let mut plan = install::enumerate(&mc, version, &profile_url, &profile);
    for download in &mut plan.downloads {
        if download.kind == install::Kind::VersionJson {
            download.present = true;
            continue;
        }
        if !official_url(&download.url) || !download.sha1.as_deref().is_some_and(valid_sha1) {
            return Err("A game dependency has no trusted source or checksum.".into());
        }
        if download.present { continue; }
        let mut candidates = Vec::new();
        for source in &sources {
            let path = match download.kind {
                install::Kind::ClientJar => source.versions_dir().join(version).join(format!("{version}.jar")),
                install::Kind::AssetIndex => source.assets_dir().join(download.dest.strip_prefix(mc.assets_dir()).map_err(|e| e.to_string())?),
                _ => source.libraries_dir().join(download.dest.strip_prefix(mc.libraries_dir()).map_err(|e| e.to_string())?),
            };
            candidates.push(path);
        }
        if download.kind == install::Kind::ClientJar {
            candidates.extend(roots.iter().map(|candidate| candidate.join(".local/minecraft").join(version).join("jars/client.jar")));
        }
        if let Some(source) = candidates.iter().find(|path| install::file_verified(path, download.sha1.as_deref())) {
            crate::instances::reject_links(&download.dest)?;
            if let Some(parent) = download.dest.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
            saturn_prepare::clone_or_copy(source, &download.dest).map_err(|e| e.to_string())?;
            download.present = true;
        }
    }
    install::fetch_plan(&mc, &plan, &mut |p| report(on, p.stage.label(), &p.current, Some(p.fraction())))
        .map_err(|e| format!("{e}. Retry setup to resume verified downloads."))?;
    let index = profile["assetIndex"]["id"].as_str().ok_or("The game profile has no asset index.")?;
    // Borrow an already complete asset store instead of duplicating it.
    let assets = sources.iter().find(|source| {
        source.assets_dir().join("indexes").join(format!("{index}.json")).is_file()
            && install::owed_assets(source, index).is_some_and(|owed| owed.is_empty())
    }).map(|source| source.assets_dir());
    let assets = match assets {
        Some(path) => path,
        None => {
            install::fetch_index_assets_with_options(&mc, index,
                &install::InstallOptions { download_workers: cfg.download_workers.clamp(1, 16) as usize },
                &mut |p| report(on, p.stage.label(), &p.current, Some(p.fraction())))
                .map_err(|e| format!("{e}. Retry setup to resume."))?;
            mc.assets_dir()
        }
    };
    let mut server = roots.iter().map(|candidate| candidate.join(".local/minecraft").join(version).join("jars/server.jar"))
        .find(|path| install::file_verified(path, Some(&pins.server_sha1)));
    if server.is_none() {
        let path = store.root().join("cache/server-jars").join(format!("{version}.jar"));
        checked_download(&http, &profile["downloads"]["server"], &path, Some(&pins.server_sha1), "Downloading game preparation input", on)?;
        server = Some(path);
    }
    let java_home = ensure_java(cfg, store, root, &profile, pins.java_major, &sources, &http, on)?;
    let output = prepared_destination(store, version);
    let options = saturn_prepare::Options {
        root: root.into(), import: true, minecraft_dir: cfg.game_dir.clone(), server_jar: server,
        java_home: Some(java_home), output: Some(output.clone()),
        inputs: saturn_prepare::artifacts::Inputs {
            version_json: Some(profile_path),
            client_jar: Some(mc.versions_dir().join(version).join(format!("{version}.jar"))),
            libraries_dir: Some(mc.libraries_dir()), assets_dir: Some(assets),
        },
    };
    // The preparer's callbacks are synchronous Fn callbacks; one coalesced UI report
    // is enough, and no Java/preparation work runs in an egui paint callback.
    let reporter = std::cell::RefCell::new(on);
    let log = |line: &str| report(&mut **reporter.borrow_mut(), "Preparing game resources", line, None);
    let progress = |fraction| report(&mut **reporter.borrow_mut(), "Preparing game resources", "Exporting native game data", Some(fraction));
    saturn_prepare::prepare_with_progress(&options, &log, &progress)?;
    saturn_prepare::add_assets("sounds", &options.root, Some(&output), options.minecraft_dir.as_deref(), &options.inputs, &log)?;
    let lacking = saturn_prepare::check(&root, &output)?;
    if !lacking.is_empty() { return Err(format!("Setup is incomplete: {}. Retry setup.", lacking.join("; "))); }
    Ok(output)
}

fn ensure_java(
    cfg: &Config, store: &Store, root: &Path, profile: &Value, major: i64,
    sources: &[MinecraftDir], http: &reqwest::blocking::Client, on: &mut dyn FnMut(Progress),
) -> Result<PathBuf, String> {
    report(on, "Checking preparation runtime", format!("Java {major}"), None);
    let compiler = !saturn_prepare::exporters::available(root);
    let mut homes = Vec::new();
    if let Some(java) = &cfg.java_path {
        if let Some(home) = java.parent().and_then(Path::parent) { homes.push(home.to_path_buf()); }
    }
    homes.extend(saturn_prepare::java::minecraft_runtimes(&store.root().join("runtime/java")));
    for source in sources { homes.extend(saturn_prepare::java::minecraft_runtimes(&source.root.join("runtime"))); }
    let find = |homes: &[PathBuf]| {
        if compiler { saturn_prepare::java::find(major, homes) } else { saturn_prepare::java::find_runtime(major, homes) }
    };
    if let Ok(java) = find(&homes) { return Ok(java.home()); }
    let component = profile["javaVersion"]["component"].as_str().ok_or("Minecraft metadata does not specify a Java runtime.")?;
    let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "windows-x64", ("windows", "aarch64") => "windows-arm64",
        ("linux", "x86_64") => "linux", ("macos", "aarch64") => "mac-os-arm64",
        ("macos", "x86_64") => "mac-os", _ => return Err("Automatic Java setup is unavailable for this platform.".into()),
    };
    safe_relative(component)?;
    let index: Value = serde_json::from_slice(&fetch_json_bytes(http, JAVA_INDEX)?).map_err(|e| e.to_string())?;
    let descriptor = &index[platform][component][0]["manifest"];
    let url = descriptor["url"].as_str().ok_or("Mojang has no matching Java runtime for this platform.")?;
    let expected = descriptor["sha1"].as_str().filter(|s| valid_sha1(s)).ok_or("Java manifest has no checksum.")?;
    let bytes = fetch_json_bytes(http, url)?;
    if format!("{:x}", sha1::Sha1::digest(&bytes)) != expected { return Err("Java manifest checksum failed.".into()); }
    let manifest: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let files = manifest["files"].as_object().ok_or("Java manifest contains no files.")?;
    let home = store.root().join("runtime/java").join(component).join(platform).join(component);
    let mut links = Vec::new();
    for (name, file) in files {
        let path = home.join(safe_relative(name)?);
        match file["type"].as_str() {
            Some("file") => {
                checked_download(http, &file["downloads"]["raw"], &path, None, "Installing preparation runtime", on)?;
                #[cfg(unix)]
                if file["executable"] == true {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
                }
            }
            Some("directory") => {
                crate::instances::reject_links(&path)?;
                fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            }
            Some("link") => links.push((path, file["target"].as_str().ok_or("Java link has no target.")?.to_string())),
            _ => return Err("Unsupported entry in Java runtime manifest.".into()),
        }
    }
    for (path, target) in links {
        let relative = path.strip_prefix(&home).map_err(|e| e.to_string())?;
        if !link_stays_inside(relative, &target) { return Err("Unsafe link in Java runtime manifest.".into()); }
        if path.exists() { continue; }
        let parent = path.parent().ok_or("Java link has no parent.")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &path).map_err(|e| e.to_string())?;
        #[cfg(not(unix))]
        fs::copy(parent.join(&target), &path).map_err(|e| e.to_string())?;
    }
    homes.insert(0, home);
    find(&homes).map(|java| java.home()).map_err(|e| format!("The downloaded Java runtime could not run the preparation tools: {e}"))
}

fn link_stays_inside(path: &Path, target: &str) -> bool {
    if target.contains('\\') || target.contains(':') { return false; }
    let mut depth = path.components().count().saturating_sub(1);
    for component in Path::new(target).components() {
        match component {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {},
            Component::ParentDir if depth > 0 => depth -= 1,
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static ID: AtomicU64 = AtomicU64::new(0);
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("saturn-setup-test-{}-{}", std::process::id(), ID.fetch_add(1, Ordering::Relaxed)));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    fn api() -> native::LaunchApi {
        native::LaunchApi::from_json(&format!(r#"{{"launch_api":"0.1.0","saturn":"test","minecraft":"{BUNDLED_MINECRAFT}","options":[{{"name":"--resources","value":"DIR"}}]}}"#)).unwrap()
    }
    fn prepared(root: &Path) {
        fs::create_dir_all(root.join("assets/minecraft")).unwrap();
        fs::write(root.join("saturn-resources.json"), serde_json::to_vec(&serde_json::json!({"schema":saturn_prepare::SCHEMA,"minecraft":BUNDLED_MINECRAFT})).unwrap()).unwrap();
        for name in ["facts.json", "model-states.json", "block-tags.json", "items.json", "registries.json", "cached-collision.nbt"] {
            fs::write(root.join(name), b"fixture").unwrap();
        }
    }
    #[test]
    fn discovery_finds_a_client_beside_a_portable_launcher() {
        let temp = Scratch::new();
        let client = temp.0.join(client_name());
        fs::write(&client, b"fixture").unwrap();
        let resources = temp.0.join("resources");
        prepared(&resources);
        let survey = survey_with(&Config::default(), &Store::with_root(temp.0.join("store")), &[temp.0.clone()], &|_| Ok(api()));
        assert_eq!(survey.client, Some(client));
        assert_eq!(survey.resources, Some(resources));
        assert!(survey.resources_ready);
    }
    #[test]
    fn stale_config_paths_do_not_hide_a_working_install() {
        let temp = Scratch::new();
        let client = temp.0.join(client_name());
        fs::write(&client, b"fixture").unwrap();
        prepared(&temp.0.join("resources"));
        let cfg = Config { client: Some(temp.0.join("missing-client")), resources: Some(temp.0.join("empty")), ..Default::default() };
        let found = survey_with(&cfg, &Store::with_root(temp.0.join("store")), &[temp.0.clone()], &|_| Ok(api()));
        assert_eq!(found.client, Some(client));
        assert!(found.resources_ready);
        assert_eq!(cfg.client, Some(temp.0.join("missing-client")), "discovery must be read-only");
    }
    #[test]
    fn a_saved_runtime_from_another_bundle_needs_setup() {
        let temp = Scratch::new();
        let store = Store::with_root(temp.0.join("store"));
        let old = Config {
            runtime: "older-launcher".into(),
            ..Default::default()
        };
        assert!(!survey_with(&old, &store, &[], &|_| Ok(api())).bundle_current);
        let current = Config {
            runtime: bundle_id().into(),
            ..Default::default()
        };
        assert!(survey_with(&current, &store, &[], &|_| Ok(api())).bundle_current);
    }
    #[test]
    fn empty_or_wrong_version_resources_are_not_ready() {
        let temp = Scratch::new();
        assert!(!resources_ready(&temp.0, BUNDLED_MINECRAFT));
        prepared(&temp.0);
        assert!(resources_ready(&temp.0, BUNDLED_MINECRAFT));
        assert!(!resources_ready(&temp.0, "wrong-version"));
        fs::remove_file(temp.0.join("facts.json")).unwrap();
        assert!(!resources_ready(&temp.0, BUNDLED_MINECRAFT));
    }
    #[test]
    fn managed_paths_do_not_touch_instances_or_worlds() {
        let store = Store::with_root("isolated");
        assert!(bundle_root(&store).starts_with(store.root().join("runtime")));
        assert!(prepared_destination(&store, BUNDLED_MINECRAFT).starts_with(store.root().join("runtime")));
        assert!(!prepared_destination(&store, BUNDLED_MINECRAFT).starts_with(store.instances()));
    }
    #[test]
    fn runtime_paths_and_download_sources_are_strict() {
        for name in ["../client.exe", "/client.exe", "C:/client.exe", "a\\b", "CON", "a/../b", ""] {
            assert!(safe_relative(name).is_err(), "{name}");
        }
        assert!(safe_relative("mods/saturn/source.java").is_ok());
        assert!(official_url("https://piston-data.mojang.com/client.jar"));
        for url in ["http://piston-data.mojang.com/x", "https://piston-data.mojang.com.evil.invalid/x", "https://evil.invalid/x", "https://user@piston-data.mojang.com/x"] {
            assert!(!official_url(url));
        }
        assert!(link_stays_inside(Path::new("bin/java"), "../lib/java"));
        assert!(!link_stays_inside(Path::new("bin/java"), "../../outside"));
    }
    fn tiny_bundle(name: &str, data: &[u8], checksum: &str) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(name, options).unwrap();
        zip.write_all(data).unwrap();
        zip.start_file("saturn-bundle.json", options).unwrap();
        let mut files = serde_json::Map::new();
        files.insert(name.into(), serde_json::json!({"size":data.len(),"sha256":checksum}));
        zip.write_all(&serde_json::to_vec(&serde_json::json!({"schema":1,"minecraft":"26.3","client":null,"files":files})).unwrap()).unwrap();
        zip.finish().unwrap().into_inner()
    }
    #[test]
    fn extraction_rejects_corruption_before_publishing() {
        let temp = Scratch::new();
        let bytes = tiny_bundle("client.bin", b"payload", &"0".repeat(64));
        assert!(unpack_bundle(&bytes, &temp.0, &mut |_| {}).is_err());
        assert!(!temp.0.join("client.bin").exists());
        let bytes = tiny_bundle("../escape", b"payload", &format!("{:x}", Sha256::digest(b"payload")));
        assert!(unpack_bundle(&bytes, &temp.0, &mut |_| {}).is_err());
    }
    #[test]
    fn runtime_extraction_is_idempotent_and_preserves_user_files() {
        let temp = Scratch::new();
        fs::write(temp.0.join("user-settings.json"), b"keep").unwrap();
        let bytes = tiny_bundle("client.bin", b"payload", &format!("{:x}", Sha256::digest(b"payload")));
        unpack_bundle(&bytes, &temp.0, &mut |_| {}).unwrap();
        let before = fs::metadata(temp.0.join("client.bin")).unwrap().modified().unwrap();
        unpack_bundle(&bytes, &temp.0, &mut |_| {}).unwrap();
        assert_eq!(before, fs::metadata(temp.0.join("client.bin")).unwrap().modified().unwrap());
        assert_eq!(fs::read(temp.0.join("user-settings.json")).unwrap(), b"keep");
    }
    #[test]
    fn setup_replaces_an_older_client_with_the_bundled_one() {
        let temp = Scratch::new();
        let store = Store::with_root(temp.0.join("store"));
        let resources = temp.0.join("own-resources");
        prepared(&resources);
        let stale = temp.0.join("old-launcher").join(client_name());
        fs::create_dir_all(stale.parent().unwrap()).unwrap();
        fs::write(&stale, b"client from an older launcher").unwrap();
        let cfg = Config {
            client: Some(stale.clone()),
            resources: Some(resources.clone()),
            ..Default::default()
        };
        let runtime = setup_in(&cfg, &store, &[], &mut |_| {}).unwrap();
        assert!(runtime.client.starts_with(bundle_root(&store)));
        assert_ne!(runtime.client, stale);
        assert_eq!(runtime.resources, resources);
    }
    #[test]
    fn embedded_client_can_set_up_without_a_developer_checkout() {
        let temp = Scratch::new();
        let store = Store::with_root(temp.0.join("store"));
        let resources = temp.0.join("own-resources");
        prepared(&resources);
        let cfg = Config { resources: Some(resources.clone()), ..Default::default() };
        let mut stages = Vec::new();
        let runtime = setup_in(&cfg, &store, &[], &mut |p| stages.push(p.title)).unwrap();
        assert!(runtime.client.starts_with(bundle_root(&store)));
        assert_eq!(runtime.resources, resources);
        assert_eq!(runtime.api.minecraft_version, BUNDLED_MINECRAFT);
        assert!(stages.iter().any(|title| title == "Installing Saturn runtime"));
        assert!(store.root().join("runtime").is_dir());
        assert!(!store.instances().exists());
    }
}

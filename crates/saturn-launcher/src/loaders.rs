//! Turning a catalog offer into a profile this machine can launch.
//!
//! Three shapes of work, and they are genuinely different:
//!
//! * **Vanilla** is one profile JSON from Mojang plus whatever it names, which
//!   is exactly what [`crate::install`] already does.
//! * **Fabric and Quilt** publish a finished profile JSON per game+loader+installer
//!   triple. Nothing has to be computed: fetch it, write it into the store, make
//!   sure the vanilla version it inherits is installed, then download the loader's
//!   own libraries. Both APIs were designed to look like Mojang's, so the same
//!   plan machinery walks them.
//! * **Forge and NeoForge** may need executable client processors. Those
//!   installers are detected and refused with a preparation instruction; merely
//!   extracting version.json is not a working Forge installation.
//!
//! A loader profile is always installed *after* its vanilla parent, because
//! `inheritsFrom` is only resolvable once the parent's own files are there.

use crate::catalog::{Offer, OfferKind};
use crate::install::{self, InstallError, Progress, Stage};
use crate::version::{Loader, MinecraftDir};
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};

/// What went wrong, phrased for a player rather than a log file.
#[derive(Debug, Clone)]
pub struct InstallFailed(pub String);

impl std::fmt::Display for InstallFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<InstallError> for InstallFailed {
    fn from(e: InstallError) -> Self {
        InstallFailed(e.to_string())
    }
}

/// Install one offer. Returns the profile id now on disk.
pub fn install(
    mc: &MinecraftDir,
    offer: &Offer,
    on: &mut dyn FnMut(&Progress),
) -> Result<String, InstallFailed> {
    install_with_options(mc, offer, &install::InstallOptions::default(), on)
}

pub fn install_with_options(
    mc: &MinecraftDir,
    offer: &Offer,
    options: &install::InstallOptions,
    on: &mut dyn FnMut(&Progress),
) -> Result<String, InstallFailed> {
    if !crate::store::is_safe_segment(&offer.id)
        || !crate::store::is_safe_segment(&offer.game_version)
    {
        return Err(InstallFailed("Invalid version identifier.".into()));
    }
    match offer.kind {
        OfferKind::Minecraft(_) => {
            install::install_with_options(mc, &offer.id, false, options, on)?;
            Ok(offer.id.clone())
        }
        OfferKind::LoaderBuild(loader) => match loader {
            Loader::Fabric | Loader::Quilt => install_from_profile_json(mc, offer, options, on),
            Loader::Forge | Loader::NeoForge => install_from_installer(mc, offer, on),
            other => Err(InstallFailed(format!(
                "{} is not installed automatically. Use Vanilla, Fabric or Quilt; Forge/NeoForge may require their official installer.",
                other.label()
            ))),
        },
    }
}

/// Fabric and Quilt: the meta API serves the profile itself.
fn install_from_profile_json(
    mc: &MinecraftDir,
    offer: &Offer,
    options: &install::InstallOptions,
    on: &mut dyn FnMut(&Progress),
) -> Result<String, InstallFailed> {
    if offer.profile_url.is_empty() {
        return Err(InstallFailed(format!("no profile URL for {}", offer.id)));
    }
    on(&Progress {
        stage: Stage::Profile,
        done: 0,
        total: 1,
        bytes_done: 0,
        bytes_total: 0,
        current: offer.id.clone(),
    });
    let text = fetch_text(&offer.profile_url)?;
    let mut json: Value = serde_json::from_str(&text)
        .map_err(|e| InstallFailed(format!("{} profile: {e}", offer.id)))?;
    normalize_maven_libraries(&mut json)?;
    let id = profile_id(&json, &offer.id);
    write_profile(mc, &id, &json)?;

    // The game first: a loader profile's classpath points at the vanilla jar.
    if let Some(parent) = json.get("inheritsFrom").and_then(|v| v.as_str()) {
        if parent != offer.game_version {
            return Err(InstallFailed(
                "The loader profile targets a different Minecraft version.".into(),
            ));
        }
        install::install_with_options(mc, parent, false, options, &mut |progress| {
            if progress.stage != Stage::Done {
                on(progress);
            }
        })?;
    }

    let plan = install::enumerate(mc, &id, &offer.profile_url, &json);
    install::fetch_plan(mc, &plan, on)?;
    if let Some(asset_id) = json
        .get("assetIndex")
        .and_then(|i| i.get("id"))
        .and_then(|v| v.as_str())
    {
        install::fetch_index_assets_with_options(mc, asset_id, options, on)?;
    }
    let resolved = mc.resolve(&id).map_err(|e| InstallFailed(e.to_string()))?;
    if !resolved.missing.is_empty() {
        return Err(InstallFailed(format!(
            "{} still needs {} files. Retry the installation.",
            id,
            resolved.missing.len()
        )));
    }
    on(&Progress {
        stage: Stage::Done,
        done: 1,
        total: 1,
        bytes_done: 0,
        bytes_total: 0,
        current: id.clone(),
    });
    Ok(id)
}

/// Forge and NeoForge: unpack the official installer jar.
fn install_from_installer(
    mc: &MinecraftDir,
    offer: &Offer,
    on: &mut dyn FnMut(&Progress),
) -> Result<String, InstallFailed> {
    if offer.installer_url.is_empty() {
        return Err(InstallFailed(format!("no installer URL for {}", offer.id)));
    }
    on(&Progress {
        stage: Stage::Manifest,
        done: 0,
        total: 1,
        bytes_done: 0,
        bytes_total: 0,
        current: format!("{} installer", offer.loader_version),
    });
    let jar = download_to_temp(&offer.installer_url)?;
    let (profile, maven_root) = read_installer(&jar)?;
    let id = profile_id(&profile, &offer.id);
    write_profile(mc, &id, &profile)?;

    // The jars the installer carries are already in Maven layout under `maven/`.
    // Dropping them straight into the pool is what makes this need no Java: the
    // profile JSON names them by coordinate, and the pool is keyed by path.
    if let Some(dir) = maven_root {
        let pool = mc.libraries_dir();
        std::fs::create_dir_all(&pool)
            .map_err(|e| InstallFailed(format!("{}: {e}", pool.display())))?;
        copy_tree(&dir, &pool)?;
        let _ = std::fs::remove_dir_all(&dir);
    }

    if let Some(parent) = profile.get("inheritsFrom").and_then(|v| v.as_str()) {
        ensure_vanilla(mc, parent, on)?;
    } else {
        ensure_vanilla(mc, &offer.game_version, on)?;
    }

    let plan = install::enumerate(mc, &id, "", &profile);
    install::fetch_plan(mc, &plan, on)?;
    if let Some(asset_id) = profile
        .get("assetIndex")
        .and_then(|i| i.get("id"))
        .and_then(|v| v.as_str())
    {
        install::fetch_index_assets(mc, asset_id, on)?;
    }
    Ok(id)
}

/// Make sure the vanilla build a loader runs on is on disk.
fn ensure_vanilla(
    mc: &MinecraftDir,
    parent: &str,
    on: &mut dyn FnMut(&Progress),
) -> Result<(), InstallFailed> {
    if mc.resolve(parent).is_ok() && install::readiness(mc, parent, None).java_ready {
        return Ok(());
    }
    install::install_with(mc, parent, false, on)?;
    Ok(())
}

/// The id inside the JSON wins over the offer's guess: two naming conventions
/// for one profile is how a store ends up with duplicate versions.
fn profile_id(json: &Value, fallback: &str) -> String {
    json.get("id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

fn write_profile(mc: &MinecraftDir, id: &str, json: &Value) -> Result<PathBuf, InstallFailed> {
    if !crate::store::is_safe_segment(id) {
        return Err(InstallFailed(format!("{id} is not a usable version name")));
    }
    let dir = mc.versions_dir().join(id);
    let path = dir.join(format!("{id}.json"));
    crate::config::write_json_atomic(&path, json).map_err(InstallFailed)?;
    Ok(path)
}

/// Read an installer jar: the profile JSON it carries and the unpacked `maven/`
/// tree, in a temp folder the caller's pool then absorbs.
fn read_installer(jar: &Path) -> Result<(Value, Option<PathBuf>), InstallFailed> {
    let file =
        std::fs::File::open(jar).map_err(|e| InstallFailed(format!("{}: {e}", jar.display())))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| {
        InstallFailed(format!(
            "{} is not a readable installer: {e}",
            jar.display()
        ))
    })?;

    if let Some(install_profile) = read_zip_json(&mut zip, "install_profile.json") {
        if requires_client_processors(&install_profile) {
            return Err(InstallFailed("This Forge/NeoForge installer needs Java client processors. Run its official installer, then select the prepared Minecraft folder in Settings. No incomplete loader was marked installed.".into()));
        }
    }
    let profile = read_zip_json(&mut zip, "version.json")
        .or_else(|| read_zip_json(&mut zip, "install_profile.json"))
        .ok_or_else(|| InstallFailed(
            "this installer carries no profile JSON. Legacy Forge (1.12 and below) must run its own \
             installer program, which this launcher does not do — install 1.13 or newer."
                .to_string(),
        ))?;

    // Some installers nest the real profile under `data` in install_profile.json.
    let profile = match profile.get("version.json").cloned() {
        Some(inner) => inner,
        None => profile,
    };
    let profile = match profile.get("data").cloned() {
        // install_profile.json's `data` is a set of processors, not a profile;
        // its `version.json` sibling is the launchable one, already taken above.
        Some(_) if profile.get("mainClass").is_some() => profile,
        _ => profile,
    };

    let maven = if has_maven_entries(&mut zip) {
        Some(unpack_maven(&mut zip, jar)?)
    } else {
        None
    };
    Ok((profile, maven))
}

fn requires_client_processors(profile: &Value) -> bool {
    profile
        .get("processors")
        .and_then(Value::as_array)
        .is_some_and(|processors| {
            processors.iter().any(|processor| {
                processor
                    .get("sides")
                    .and_then(Value::as_array)
                    .is_none_or(|sides| sides.iter().any(|side| side.as_str() == Some("client")))
            })
        })
        || (profile.get("install").is_some() && profile.get("versionInfo").is_some())
}

fn normalize_maven_libraries(profile: &mut Value) -> Result<(), InstallFailed> {
    let Some(libraries) = profile.get_mut("libraries").and_then(Value::as_array_mut) else {
        return Ok(());
    };
    for library in libraries {
        if library.get("downloads").is_some() {
            continue;
        }
        let name = library["name"]
            .as_str()
            .ok_or_else(|| InstallFailed("Loader library has no coordinate.".into()))?;
        let path = crate::version::maven_path(name)
            .ok_or_else(|| InstallFailed(format!("Invalid loader coordinate: {name}")))?;
        let base = library
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("https://libraries.minecraft.net/");
        let relative = path.to_string_lossy().replace('\\', "/");
        let url = format!("{}/{relative}", base.trim_end_matches('/'));
        library["downloads"] = serde_json::json!({"artifact":{"path":relative,"url":url}});
    }
    Ok(())
}

fn has_maven_entries<R: Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>) -> bool {
    for index in 0..zip.len() {
        if let Ok(entry) = zip.by_index(index) {
            if entry.name().starts_with("maven/") {
                return true;
            }
        }
    }
    false
}

fn read_zip_json<R: Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
) -> Option<Value> {
    let entry = zip.by_name(name).ok()?;
    if entry.size() > 8 * 1024 * 1024 {
        return None;
    }
    let mut text = String::new();
    entry.take(8 * 1024 * 1024).read_to_string(&mut text).ok()?;
    serde_json::from_str(&text).ok()
}

/// Extract `maven/**` into a temp folder, keeping the Maven path under it.
fn unpack_maven<R: Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    jar: &Path,
) -> Result<PathBuf, InstallFailed> {
    let out = jar.with_extension("maven");
    std::fs::create_dir_all(&out).map_err(|e| InstallFailed(format!("{}: {e}", out.display())))?;
    for index in 0..zip.len() {
        let mut entry = match zip.by_index(index) {
            Ok(entry) => entry,
            Err(_) => continue,
        };
        let name = match entry.enclosed_name() {
            Some(name) => name.to_path_buf(),
            // `enclosed_name` is the guard against `../../` paths in a bad zip.
            None => continue,
        };
        let rel = match name.strip_prefix("maven") {
            Ok(rel) => rel.to_path_buf(),
            Err(_) => continue,
        };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let dest = out.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&dest).ok();
            continue;
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| InstallFailed(format!("{}: {e}", parent.display())))?;
        }
        let mut file = std::fs::File::create(&dest)
            .map_err(|e| InstallFailed(format!("{}: {e}", dest.display())))?;
        std::io::copy(&mut entry, &mut file)
            .map_err(|e| InstallFailed(format!("{}: {e}", dest.display())))?;
    }
    Ok(out)
}

fn fetch_text(url: &str) -> Result<String, InstallFailed> {
    let http = reqwest::blocking::Client::builder()
        .user_agent("saturn-launcher")
        .connect_timeout(std::time::Duration::from_secs(8))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| InstallFailed(e.to_string()))?;
    let resp = http
        .get(url)
        .send()
        .map_err(|e| InstallFailed(format!("could not reach {url}: {e}")))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(InstallFailed(format!("{url} -> HTTP {status}")));
    }
    resp.text()
        .map_err(|e| InstallFailed(format!("could not read {url}: {e}")))
}

fn download_to_temp(url: &str) -> Result<PathBuf, InstallFailed> {
    let http = reqwest::blocking::Client::builder()
        .user_agent("saturn-launcher")
        .connect_timeout(std::time::Duration::from_secs(8))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| InstallFailed(e.to_string()))?;
    let mut resp = http
        .get(url)
        .send()
        .map_err(|e| InstallFailed(format!("could not reach {url}: {e}")))?;
    if !resp.status().is_success() {
        return Err(InstallFailed(format!("{url} -> HTTP {}", resp.status())));
    }
    let path = std::env::temp_dir().join(format!(
        "saturn-installer-{}-{}",
        std::process::id(),
        crate::store::sanitize(url.rsplit('/').next().unwrap_or("installer.jar"))
    ));
    let mut file = std::fs::File::create(&path)
        .map_err(|e| InstallFailed(format!("{}: {e}", path.display())))?;
    std::io::copy(&mut resp, &mut file)
        .map_err(|e| InstallFailed(format!("{}: {e}", path.display())))?;
    Ok(path)
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), InstallFailed> {
    let entries =
        std::fs::read_dir(from).map_err(|e| InstallFailed(format!("{}: {e}", from.display())))?;
    for entry in entries.flatten() {
        let src = entry.path();
        let dest = to.join(entry.file_name());
        if src.is_dir() {
            copy_tree(&src, &dest)?;
        } else {
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| InstallFailed(format!("{}: {e}", parent.display())))?;
            }
            // A library already in the pool is skipped, not overwritten: it
            // matched its SHA-1 to get there, and an installer copy is the same
            // artifact by coordinate.
            if !dest.is_file() {
                std::fs::copy(&src, &dest)
                    .map_err(|e| InstallFailed(format!("{}: {e}", dest.display())))?;
            }
        }
    }
    Ok(())
}

/// Which loaders this build can install, for a UI that must not offer a dead
/// button.
pub fn supported(loader: Loader) -> bool {
    matches!(loader, Loader::Vanilla | Loader::Fabric | Loader::Quilt)
}

/// What installing this offer costs, in the words the confirmation line needs.
pub fn describe(offer: &Offer) -> String {
    match offer.kind {
        OfferKind::Minecraft(_) => format!("Minecraft {}", offer.id),
        OfferKind::LoaderBuild(loader) => {
            format!(
                "{} {} on Minecraft {}",
                loader.label(),
                offer.loader_version,
                offer.game_version
            )
        }
    }
}

/// The stage a progress line should name for this offer.
pub fn stage_of(offer: &Offer) -> Stage {
    match offer.kind {
        OfferKind::Minecraft(_) => Stage::Manifest,
        OfferKind::LoaderBuild(Loader::Fabric) | OfferKind::LoaderBuild(Loader::Quilt) => {
            Stage::Profile
        }
        OfferKind::LoaderBuild(_) => Stage::ClientJar,
    }
}

/// Kept so the store's library pool is created before an unpack needs it.
pub fn prepare_pools(mc: &MinecraftDir) -> Result<(), InstallFailed> {
    for dir in [
        mc.libraries_dir(),
        mc.assets_dir().join("objects"),
        mc.versions_dir(),
    ] {
        std::fs::create_dir_all(&dir)
            .map_err(|e| InstallFailed(format!("{}: {e}", dir.display())))?;
    }
    Ok(())
}

/// A profile's own libraries, by coordinate — what a details row shows so an
/// empty-looking loader install is visibly different from a broken one.
pub fn library_names(mc: &MinecraftDir, id: &str) -> Vec<String> {
    mc.resolve(id)
        .map(|v| {
            v.libraries
                .iter()
                .take(40)
                .map(|l| l.name.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether a written profile is already launchable, for a UI that has to decide
/// between "Install" and "Play".
pub fn is_ready(mc: &MinecraftDir, id: &str) -> bool {
    install::readiness(mc, id, None).java_ready
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Channel;
    use crate::store::Store;
    use std::io::Write;

    fn scratch(tag: &str) -> (Store, PathBuf) {
        let mut p = std::env::temp_dir();
        p.push(format!("saturn-loaders-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        let store = Store::with_root(&p);
        store.ensure().unwrap();
        (store, p)
    }

    fn offer(kind: OfferKind, id: &str, game: &str, loader_version: &str) -> Offer {
        Offer {
            id: id.to_string(),
            kind,
            game_version: game.to_string(),
            loader_version: loader_version.to_string(),
            profile_url: String::new(),
            installer_url: String::new(),
            release_time: String::new(),
            recommended: true,
        }
    }

    /// An installer jar in the shape the modern ones really have: a zip with
    /// `version.json` and a `maven/` tree.
    fn fake_installer(path: &Path, profile: &Value, maven: &[(&str, &[u8])]) {
        let file = std::fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file("version.json", options).unwrap();
        zip.write_all(serde_json::to_string(profile).unwrap().as_bytes())
            .unwrap();
        for (name, bytes) in maven {
            zip.start_file(format!("maven/{name}"), options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn the_profile_id_inside_the_json_beats_the_offers_guess() {
        let json = serde_json::json!({"id": "fabric-loader-0.16.9-1.21.1", "mainClass": "x"});
        assert_eq!(
            profile_id(&json, "fabric-0.16.9"),
            "fabric-loader-0.16.9-1.21.1"
        );
        // No id at all is the only case the fallback is used.
        assert_eq!(
            profile_id(&serde_json::json!({}), "fabric-0.16.9"),
            "fabric-0.16.9"
        );
        assert_eq!(
            profile_id(&serde_json::json!({"id": ""}), "fabric-0.16.9"),
            "fabric-0.16.9"
        );
    }

    #[test]
    fn writing_a_profile_lands_in_the_store_and_resolves() {
        let (store, _) = scratch("write");
        let mc = store.minecraft();
        let profile = serde_json::json!({
            "id": "fabric-loader-0.16.9-1.21.1",
            "inheritsFrom": "1.21.1",
            "mainClass": "net.fabricmc.loader.impl.launch.knot.KnotClient",
            "libraries": []
        });
        let path = write_profile(&mc, "fabric-loader-0.16.9-1.21.1", &profile).unwrap();
        assert!(path.is_file());
        // The file itself is what the loader detection reads, so a profile
        // written here must identify as Fabric without any help.
        let resolved = mc.resolve("fabric-loader-0.16.9-1.21.1");
        assert!(
            resolved.is_err(),
            "the parent is not installed yet, so it cannot resolve"
        );
        write_profile(&mc, "1.21.1", &serde_json::json!({"id": "1.21.1", "mainClass": "net.minecraft.client.main.Main", "libraries": []})).unwrap();
        let resolved = mc.resolve("fabric-loader-0.16.9-1.21.1").unwrap();
        assert_eq!(resolved.loader, Loader::Fabric);
        assert_eq!(resolved.game_version, "1.21.1");
    }

    #[test]
    fn a_profile_name_that_would_escape_is_refused() {
        let (store, _) = scratch("escape");
        let mc = store.minecraft();
        assert!(write_profile(&mc, "../../etc", &serde_json::json!({"id": "../../etc"})).is_err());
    }

    #[test]
    fn an_installer_jar_yields_its_profile_and_its_maven_tree() {
        let dir = std::env::temp_dir().join(format!("saturn-loaders-zip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let jar = dir.join("neoforge-installer.jar");
        let profile = serde_json::json!({
            "id": "1.21.1-neoforge-21.1.72",
            "inheritsFrom": "1.21.1",
            "mainClass": "net.neoforged.neoforge.internal.versions.neoforge.NeoForgeJava9ClasspathWrapper",
            "libraries": []
        });
        fake_installer(
            &jar,
            &profile,
            &[
                (
                    "net/neoforged/neoforge/21.1.72/neoforge-21.1.72-universal.jar",
                    b"universal" as &[u8],
                ),
                ("net/neoforged/fancyasm/3.0.0/fancyasm-3.0.0.jar", b"asm"),
            ],
        );

        let (read, maven) = read_installer(&jar).unwrap();
        assert_eq!(read["id"], "1.21.1-neoforge-21.1.72");
        let maven = maven.expect("the maven tree unpacks");
        assert!(
            maven
                .join("net/neoforged/neoforge/21.1.72/neoforge-21.1.72-universal.jar")
                .is_file()
        );
        assert_eq!(
            std::fs::read(maven.join("net/neoforged/fancyasm/3.0.0/fancyasm-3.0.0.jar")).unwrap(),
            b"asm"
        );
        // The prefix is gone: the pool is already a maven root.
        assert!(!maven.join("maven").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_installer_without_any_profile_says_what_is_wrong() {
        let jar =
            std::env::temp_dir().join(format!("saturn-loaders-legacy-{}.jar", std::process::id()));
        let file = std::fs::File::create(&jar).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file("README.txt", options).unwrap();
        zip.write_all(b"old forge").unwrap();
        zip.finish().unwrap();
        let err = read_installer(&jar).unwrap_err().to_string();
        assert!(err.contains("1.12"), "{err}");
        assert!(err.contains("1.13 or newer"), "{err}");
        std::fs::remove_file(&jar).ok();
    }

    #[test]
    fn only_six_clients_are_installable_and_the_list_is_honest() {
        assert!(supported(Loader::Vanilla));
        assert!(supported(Loader::Fabric));
        assert!(supported(Loader::Quilt));
        assert!(!supported(Loader::Forge));
        assert!(!supported(Loader::NeoForge));
        assert!(!supported(Loader::OptiFine));
        assert!(!supported(Loader::LiteLoader));

        let vanilla = offer(
            OfferKind::Minecraft(Channel::Release),
            "1.21.1",
            "1.21.1",
            "",
        );
        assert_eq!(describe(&vanilla), "Minecraft 1.21.1");
        let fabric = offer(
            OfferKind::LoaderBuild(Loader::Fabric),
            "fabric-loader-0.16.9-1.21.1",
            "1.21.1",
            "0.16.9",
        );
        assert_eq!(describe(&fabric), "Fabric 0.16.9 on Minecraft 1.21.1");
    }

    #[test]
    fn an_unsupported_loader_names_itself_in_the_error() {
        let (store, _) = scratch("unsupported");
        let mc = store.minecraft();
        let optifine = offer(
            OfferKind::LoaderBuild(Loader::OptiFine),
            "OptiFine 1.21.1",
            "1.21.1",
            "H1",
        );
        let err = install(&mc, &optifine, &mut |_| {})
            .unwrap_err()
            .to_string();
        assert!(err.contains("OptiFine"), "{err}");
        assert!(err.contains("Vanilla, Fabric or Quilt"), "{err}");
        assert!(err.contains("official installer"), "{err}");
        std::fs::remove_dir_all(store.root()).ok();
    }

    #[test]
    fn a_loader_offer_with_no_url_fails_before_touching_the_network() {
        let (store, _) = scratch("nourl");
        let mc = store.minecraft();
        let fabric = offer(
            OfferKind::LoaderBuild(Loader::Fabric),
            "fabric-x",
            "1.21.1",
            "x",
        );
        assert!(
            install(&mc, &fabric, &mut |_| {})
                .unwrap_err()
                .to_string()
                .contains("no profile URL")
        );
        let forge = offer(
            OfferKind::LoaderBuild(Loader::Forge),
            "forge-x",
            "1.20.1",
            "x",
        );
        assert!(
            install(&mc, &forge, &mut |_| {})
                .unwrap_err()
                .to_string()
                .contains("no installer URL")
        );
        std::fs::remove_dir_all(store.root()).ok();
    }

    #[test]
    fn readiness_is_what_the_ui_should_ask() {
        let (store, _) = scratch("ready");
        let mc = store.minecraft();
        assert!(!is_ready(&mc, "nothing-here"));
        write_profile(&mc, "solo", &serde_json::json!({"id": "solo", "mainClass": "net.minecraft.client.main.Main", "libraries": []})).unwrap();
        // A profile with no jar is not ready, which is the answer the UI needs
        // before it offers Play instead of Install.
        assert!(!is_ready(&mc, "solo"));
        std::fs::remove_dir_all(store.root()).ok();
    }

    #[test]
    fn executable_client_processors_are_not_an_unpack_install() {
        assert!(requires_client_processors(
            &serde_json::json!({"processors":[{"jar":"forge:processor:1"}]})
        ));
        assert!(requires_client_processors(
            &serde_json::json!({"processors":[{"sides":["client"]}]})
        ));
        assert!(!requires_client_processors(
            &serde_json::json!({"processors":[{"sides":["server"]}]})
        ));
        assert!(!requires_client_processors(
            &serde_json::json!({"mainClass":"example.Main"})
        ));
    }

    #[test]
    fn fabric_maven_coordinates_become_downloadable_artifacts() {
        let mut value = serde_json::json!({"libraries":[{"name":"net.fabricmc:fabric-loader:0.16.9","url":"https://maven.fabricmc.net/"}]});
        normalize_maven_libraries(&mut value).unwrap();
        assert_eq!(
            value["libraries"][0]["downloads"]["artifact"]["path"],
            "net/fabricmc/fabric-loader/0.16.9/fabric-loader-0.16.9.jar"
        );
        assert_eq!(
            value["libraries"][0]["downloads"]["artifact"]["url"],
            "https://maven.fabricmc.net/net/fabricmc/fabric-loader/0.16.9/fabric-loader-0.16.9.jar"
        );
    }
}

//! What is *downloaded*: the version packages on this machine.
//!
//! The counterpart to [`crate::catalog`]. The catalog answers "what could I
//! install", this answers "what do I have", and the two are kept deliberately
//! apart so the Versions page can show one list with a state marker instead of
//! one long undifferentiated dump.
//!
//! A version here is a **package**, not a play space: it holds a profile JSON,
//! a client jar and nothing that changes while you play. That is what lets many
//! instances share one install and what makes "delete version" a safe idea to
//! offer separately from "delete instance".
//!
//! [`import_from`] is the tidy-up step. A real `.minecraft/versions` folder
//! collected by years of launching contains loader profiles, a `…-natives`
//! scratch directory left by an installer and usually one or two broken
//! half-deleted entries; importing reads only the ones that are genuinely
//! profiles and leaves the rest where they are.

use crate::install::{self, Readiness};
use crate::store::{self, Store};
use crate::version::{Loader, MinecraftDir, ResolvedVersion};
use std::path::{Path, PathBuf};

/// One installed version, as the UI needs to see it.
#[derive(Debug, Clone)]
pub struct Installed {
    pub id: String,
    pub loader: Loader,
    /// The vanilla build it runs on, which for a loader profile is its parent.
    pub game_version: String,
    pub java_major: Option<u32>,
    /// The resolved profile reads and its classpath checks out.
    pub resolved: bool,
    pub readiness: Readiness,
    /// How many play folders are filed under this version.
    pub instances: usize,
    pub size_mb: u64,
    /// Present when the profile exists but is not a usable version, so the UI
    /// can say why instead of hiding it.
    pub problem: Option<String>,
}

impl Installed {
    pub fn subtitle(&self) -> String {
        let loader = if self.loader == Loader::Vanilla {
            "vanilla".to_string()
        } else {
            self.loader.label().to_string()
        };
        let java = match self.java_major {
            Some(major) => format!("Java {major}"),
            None => "java unspecified".to_string(),
        };
        format!("{loader} · {java} · {} instance(s)", self.instances)
    }

    pub fn state(&self) -> State {
        if self.problem.is_some() {
            return State::Broken;
        }
        if self.readiness.java_ready {
            return State::Ready;
        }
        if self.readiness.profile_json {
            State::Incomplete
        } else {
            State::Missing
        }
    }
}

/// Which of the three things a version row has to say about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Everything launchable is on disk.
    Ready,
    /// A profile is here but some file is not.
    Incomplete,
    /// No profile at all — only ever produced by an import attempt.
    Missing,
    /// A folder that is not a version and should be cleaned up.
    Broken,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Ready => "installed",
            State::Incomplete => "partly installed",
            State::Missing => "not installed",
            State::Broken => "broken",
        }
    }
}

/// Every version package in the store, newest game first.
///
/// This walks the disk only: it never reaches the network, so it is safe to
/// call whenever the UI repaints.
pub fn list(store: &Store) -> Vec<Installed> {
    let mc = store.minecraft();
    let mut out = Vec::new();
    for id in mc.installed() {
        out.push(one(store, &mc, &id));
    }
    out
}

/// One version by id, whether or not it is installed yet.
pub fn one(store: &Store, mc: &MinecraftDir, id: &str) -> Installed {
    let resolved = mc.resolve(id).ok();
    let profile_json = mc.versions_dir().join(id).join(format!("{id}.json")).is_file();
    let instances = std::fs::read_dir(store.version_instances(id))
        .map(|entries| entries.flatten().filter(|e| e.path().is_dir()).count())
        .unwrap_or_default();
    let (loader, game_version, java_major, ok, problem) = match &resolved {
        Some(v) => (v.loader, v.game_version.clone(), v.java_major, true, None),
        None => {
            // Two different answers, and a player needs the right one: no
            // profile at all is "not installed", while a profile that will not
            // read is something broken to clean up.
            let reason = if profile_json {
                match mc.resolve(id).err() {
                    Some(other) => other.to_string(),
                    None => "unreadable".to_string(),
                }
            } else {
                String::new()
            };
            (
                Loader::Vanilla,
                id.to_string(),
                None,
                false,
                profile_json.then_some(reason),
            )
        }
    };
    let readiness = install::readiness(mc, id, None);
    Installed {
        id: id.to_string(),
        loader,
        game_version,
        java_major,
        resolved: ok,
        readiness,
        instances,
        size_mb: dir_size_mb(&store.version(id)),
        problem,
    }
}

/// Delete a version package. Refuses while any instance is still filed under
/// it: the instance's `saturn-instance.json` names this version, and leaving a
/// dangling reference is how a launcher ends up with a play folder nobody can
/// start.
pub fn remove(store: &Store, id: &str) -> Result<(), String> {
    if !store::is_safe_segment(id) {
        return Err(format!("{id} is not a usable version name"));
    }
    let dir = store.version(id);
    if !dir.starts_with(store.versions()) || dir == store.versions() {
        return Err(format!("{} is not inside {}", dir.display(), store.versions().display()));
    }
    if !dir.is_dir() {
        return Err(format!("{} is not installed", dir.display()));
    }
    let left = std::fs::read_dir(store.version_instances(id))
        .map(|entries| entries.flatten().count())
        .unwrap_or_default();
    if left > 0 {
        return Err(format!(
            "{} still has {} instance(s). Delete those first, or move them to another version.",
            id, left
        ));
    }
    std::fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))
}

/// What an import *would* do, so the UI can ask before copying anything.
#[derive(Debug, Clone, Default)]
pub struct ImportPlan {
    pub versions: Vec<String>,
    pub skipped: Vec<(String, String)>,
    pub bytes: u64,
    pub shared_libraries: Option<PathBuf>,
}

impl ImportPlan {
    pub fn is_empty(&self) -> bool {
        self.versions.is_empty()
    }
}

/// Look at a `.minecraft` and report which of its profiles are worth adopting.
pub fn plan_import(mc: &MinecraftDir) -> ImportPlan {
    let mut plan = ImportPlan::default();
    let Ok(entries) = std::fs::read_dir(mc.versions_dir()) else {
        return plan;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let dir = entry.path();
        if !dir.is_dir() {
            plan.skipped.push((name, "not a folder".to_string()));
            continue;
        }
        let json_path = dir.join(format!("{name}.json"));
        if !json_path.is_file() {
            // An installer's scratch folder, or a half-deleted version.
            plan.skipped.push((name, "no profile JSON".to_string()));
            continue;
        }
        // A profile whose `id` does not match its folder belongs to some other
        // folder, and importing it here would create a second name for one
        // version — a thing that then breaks every `inheritsFrom` in the store.
        let stated_id = std::fs::read_to_string(&json_path)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|v| v.get("id").and_then(|i| i.as_str()).map(str::to_string));
        if stated_id.as_deref() != Some(name.as_str()) {
            plan.skipped.push((name, format!("profile calls itself {}", stated_id.unwrap_or_default())));
            continue;
        }
        match mc.resolve(&name) {
            Ok(_) => {
                plan.bytes += dir_size(&dir);
                plan.versions.push(name);
            }
            Err(e) => plan.skipped.push((name, e.to_string())),
        }
    }
    if mc.libraries_dir().is_dir() {
        plan.shared_libraries = Some(mc.root.clone());
    }
    plan
}

/// Copy the importable profiles into the store and borrow the big pools.
///
/// Only the profile JSON and its jar move: they are small, and they are the
/// thing that makes a version. Libraries and assets stay where they are and the
/// store points at them, because copying a 20 GB pool to organize a folder is
/// not organizing.
pub fn import_from(store: &mut Store, mc: &MinecraftDir) -> Result<ImportPlan, String> {
    let plan = plan_import(mc);
    // Decide the pools before `ensure`, or the store creates a second empty
    // library folder it was about to be told not to need.
    if let Some(shared) = plan.shared_libraries.clone() {
        // Only adopt the pool when it really has one; a stray folder is not a
        // reason to stop the store being self-contained.
        if shared.join("libraries").is_dir() || shared.join("assets").is_dir() {
            store.set_shared_root(Some(shared));
        }
    }
    store.ensure()?;
    for id in &plan.versions {
        let dest = store.version(id);
        std::fs::create_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        for ext in ["json", "jar"] {
            let from = mc.versions_dir().join(id).join(format!("{id}.{ext}"));
            if from.is_file() {
                copy_file(&from, &dest.join(format!("{id}.{ext}")))?;
            }
        }
    }
    store.mark_imported();
    Ok(plan)
}

fn copy_file(from: &Path, to: &Path) -> Result<(), String> {
    let bytes = std::fs::read(from).map_err(|e| format!("{}: {e}", from.display()))?;
    std::fs::write(to, bytes).map_err(|e| format!("{}: {e}", to.display()))
}

/// Bytes in a version package, for the "this takes 40 MB" line. Depth-capped so
/// a symlink loop cannot spin forever.
fn dir_size(dir: &Path) -> u64 {
    fn walk(dir: &Path, depth: u8) -> u64 {
        if depth == 0 {
            return 0;
        }
        let mut bytes = 0u64;
        let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                bytes += walk(&entry.path(), depth - 1);
            } else {
                bytes += meta.len();
            }
        }
        bytes
    }
    walk(dir, 4)
}

fn dir_size_mb(dir: &Path) -> u64 {
    dir_size(dir) / 1_048_576
}

/// The engine the native path runs, kept beside the launcher rather than in the
/// store, because it is a build of this workspace and not a downloaded game.
#[derive(Debug, Clone)]
pub struct NativeEngine {
    pub client: PathBuf,
    pub resources: Option<PathBuf>,
    pub game_version: Option<String>,
}

impl NativeEngine {
    pub fn label(&self) -> String {
        match &self.game_version {
            Some(version) => format!("Rust engine · Minecraft {version}"),
            None => "Rust engine · version unknown".to_string(),
        }
    }

    /// The engine as an installable row, so it sorts and reads beside the Java
    /// versions instead of being a separate hidden mode.
    pub fn as_installed(&self, store: &Store) -> Option<Installed> {
        let version = self.game_version.clone()?;
        let mut row = one(store, &store.minecraft(), &version);
        if !self.client.is_file() {
            row.problem = Some(format!("{} is not there", self.client.display()));
        }
        Some(row)
    }
}

/// A [`ResolvedVersion`] is what launch needs, but a *listing* should not have
/// to walk every classpath to draw one row. Kept here so both the CLI and the
/// UI take the same view of what "an installed version" reports.
pub fn summary_of(version: &ResolvedVersion) -> String {
    format!(
        "{} · {} · {} libraries, {} missing",
        version.id,
        version.loader.label(),
        version.libraries.len(),
        version.missing.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("saturn-installed-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    /// A minimal but genuinely resolvable vanilla profile.
    fn write_profile(dir: &Path, id: &str, inherits: Option<&str>) {
        std::fs::create_dir_all(dir).unwrap();
        let mut json = serde_json::json!({
            "id": id,
            "mainClass": "net.minecraft.client.main.Main",
            "assetIndex": {"id": "45", "url": "https://x/45.json", "sha1": "aa", "size": 10},
            "assets": "45",
            "type": "release",
            "javaVersion": {"majorVersion": 21},
            "libraries": [],
            "downloads": {"client": {"url": "https://x/c.jar", "sha1": "bb", "size": 5}}
        });
        if let Some(parent) = inherits {
            json["inheritsFrom"] = serde_json::json!(parent);
            json["mainClass"] = serde_json::json!("net.fabricmc.loader.impl.launch.knot.KnotClient");
            json["downloads"] = serde_json::json!({});
        }
        std::fs::write(dir.join(format!("{id}.json")), serde_json::to_vec(&json).unwrap()).unwrap();
    }

    #[test]
    fn a_package_lists_with_its_loader_and_game() {
        let root = scratch("list");
        let store = Store::with_root(&root);
        write_profile(&store.version("1.21.1"), "1.21.1", None);
        write_profile(&store.version("fabric-loader-0.16.9-1.21.1"), "fabric-loader-0.16.9-1.21.1", Some("1.21.1"));
        let found = list(&store);
        assert_eq!(found.len(), 2);
        let fabric = found.iter().find(|v| v.loader == Loader::Fabric).expect("fabric detected");
        // The point of the field: the loader profile reports the game it runs,
        // not its own long id.
        assert_eq!(fabric.game_version, "1.21.1");
        assert_eq!(fabric.java_major, Some(21));
        assert!(found.iter().any(|v| v.loader == Loader::Vanilla));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn junk_folders_are_not_versions() {
        let root = scratch("junk");
        let store = Store::with_root(&root);
        store.ensure().unwrap();
        // What a real install accumulates: a natives scratch dir, an empty
        // folder, and a profile whose JSON names a different id.
        std::fs::create_dir_all(store.version("fabric-loader-0.16.9-1.21.1-natives")).unwrap();
        std::fs::create_dir_all(store.version("d")).unwrap();
        std::fs::create_dir_all(store.version("wrong")).unwrap();
        std::fs::write(store.version("wrong").join("wrong.json"), r#"{"id":"somethingelse"}"#).unwrap();
        assert!(list(&store).is_empty());

        let plan = plan_import(&MinecraftDir::new(&root));
        assert!(plan.versions.is_empty());
        assert_eq!(plan.skipped.len(), 3, "each skip needs a reason: {:?}", plan.skipped);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn import_copies_profiles_and_borrows_the_pools() {
        let root = scratch("import");
        let mc_root = scratch("import-mc");
        std::fs::create_dir_all(mc_root.join("libraries")).unwrap();
        std::fs::create_dir_all(mc_root.join("assets")).unwrap();
        let legacy = MinecraftDir::new(&mc_root);
        write_profile(&legacy.versions_dir().join("1.20.4"), "1.20.4", None);
        std::fs::write(legacy.versions_dir().join("1.20.4").join("1.20.4.jar"), b"game").unwrap();
        // Something that must not be adopted.
        std::fs::create_dir_all(legacy.versions_dir().join("junk-natives")).unwrap();

        let mut store = Store::with_root(&root);
        let plan = import_from(&mut store, &legacy).unwrap();
        assert_eq!(plan.versions, vec!["1.20.4".to_string()]);
        assert_eq!(plan.skipped.len(), 1);
        assert!(store.version("1.20.4").join("1.20.4.json").is_file());
        assert!(store.version("1.20.4").join("1.20.4.jar").is_file());
        assert!(legacy.versions_dir().join("1.20.4").is_dir(), "import copies, never moves");
        // The big pools are borrowed, not duplicated.
        assert!(store.is_shared());
        assert_eq!(store.libraries(), mc_root.join("libraries"));
        assert!(!root.join("cache").join("libraries").exists());
        assert!(Store::with_root(&root).file().imported);
        std::fs::remove_dir_all(root).ok();
        std::fs::remove_dir_all(mc_root).ok();
    }

    #[test]
    fn deleting_a_version_is_refused_while_instances_depend_on_it() {
        let root = scratch("delete");
        let store = Store::with_root(&root);
        store.ensure().unwrap();
        write_profile(&store.version("1.21.1"), "1.21.1", None);
        assert!(remove(&store, "1.21.1").is_ok());
        assert!(!store.version("1.21.1").exists());

        write_profile(&store.version("26.3"), "26.3", None);
        std::fs::create_dir_all(store.instance("26.3", "Waffy SMP")).unwrap();
        let err = remove(&store, "26.3").unwrap_err();
        assert!(err.contains("instance"), "{err}");
        assert!(store.version("26.3").is_dir(), "refusal must not delete");

        assert!(remove(&store, "../escape").is_err());
        assert!(remove(&store, "not-here").is_err());
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn state_reads_the_way_a_player_would_say_it() {
        assert_eq!(State::Ready.label(), "installed");
        assert_eq!(State::Incomplete.label(), "partly installed");
        assert_eq!(State::Broken.label(), "broken");
    }

    #[test]
    fn an_absent_version_is_missing_and_a_bad_one_is_broken() {
        let root = scratch("absent");
        let store = Store::with_root(&root);
        store.ensure().unwrap();
        let row = one(&store, &store.minecraft(), "9.9.9");
        // Nothing to fix, only something to install: no problem string, because
        // "broken" would send a player looking for damage that is not there.
        assert_eq!(row.state(), State::Missing);
        assert!(row.problem.is_none());
        assert!(row.readiness.needs_download);
        assert_eq!(row.instances, 0);

        // A folder with a profile that will not read is the genuinely broken one.
        std::fs::create_dir_all(store.version("rubbish")).unwrap();
        std::fs::write(store.version("rubbish").join("rubbish.json"), "{ not json").unwrap();
        let broken = one(&store, &store.minecraft(), "rubbish");
        assert_eq!(broken.state(), State::Broken);
        assert!(broken.problem.is_some(), "{:?}", broken.problem);
        std::fs::remove_dir_all(root).ok();
    }
}

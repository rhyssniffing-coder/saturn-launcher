//! Getting what is already on disk into the store's layout, once, on first run.
//!
//! Two things need filing away. Instances that live directly under `instances/`
//! have to move into `instances/<version>/<name>`, and version profiles that a
//! `.minecraft` accumulated over years have to be read and adopted one at a
//! time. Both are done exactly once and recorded in `store.json`, because a
//! migration that runs every start will eventually run against a half-finished
//! move.
//!
//! The awkward case is real and handled: a folder called `26.3` sitting under
//! `instances/` has to become `instances/26.3/26.3`, where the destination
//! bucket is the very path being moved. Every such move goes through a sibling
//! staging name first, and the bucket is only re-created after the move, so a
//! rename can never try to put a folder inside its own destination.
//!
//! Nothing is deleted. A folder that turns out not to be an instance is left
//! exactly where it was and reported.

use crate::installed::{self, ImportPlan};
use crate::store::{self, Store};
use crate::version::MinecraftDir;
use std::path::{Path, PathBuf};

/// What the pass did, in the order a player would want to read it.
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// `(from, to)` for each instance that moved.
    pub moved: Vec<(PathBuf, PathBuf)>,
    pub import: Option<ImportPlan>,
    /// Folders under `instances/` that were not instances and were left alone.
    pub untouched: Vec<String>,
    pub notes: Vec<String>,
}

impl Report {
    pub fn did_anything(&self) -> bool {
        !self.moved.is_empty() || self.import.as_ref().is_some_and(|p| !p.is_empty())
    }

    /// One line per change, for the log page.
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (from, to) in &self.moved {
            let name = from.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            out.push(format!("moved instance {name} to {}", to.display()));
        }
        if let Some(plan) = &self.import {
            for id in &plan.versions {
                out.push(format!("adopted version {id}"));
            }
            for (name, why) in &plan.skipped {
                out.push(format!("left {name}: {why}"));
            }
        }
        out.extend(self.notes.clone());
        out
    }
}

/// The markers that say "this folder is a play space" rather than "this folder
/// is a version bucket". The game or a previous launcher wrote at least one of
/// them the first time the instance ran.
fn looks_like_instance(dir: &Path) -> bool {
    [
        "saves",
        "options.txt",
        "logs",
        crate::config::Config::PROFILE,
        "saturn-instance.json",
        "saturn-graphics.txt",
        "resourcepacks",
    ]
    .iter()
    .any(|name| dir.join(name).exists())
}

/// Where an old flat instance belongs now. The profile's own `version` wins,
/// then the machine's default, then a version-shaped prefix of the folder name
/// — which is what files `26.3-dev` beside `26.3` instead of in a junk drawer.
fn version_for(dir: &Path, name: &str, machine_version: &str, installed: &[String]) -> String {
    let from_profile = store::read_json(&dir.join(crate::config::Config::PROFILE))
        .and_then(|v| v.get("version").and_then(|s| s.as_str()).map(str::to_string))
        .filter(|s| !s.is_empty());
    if let Some(version) = from_profile {
        return version;
    }
    if !machine_version.is_empty() {
        return machine_version.to_string();
    }
    if installed.iter().any(|id| id == name) {
        return name.to_string();
    }
    // `26.3-dev`, `1.20.4-modded`: take the longest installed version the name
    // starts with, so a folder named after its version files under it.
    let mut best: Option<&String> = None;
    for id in installed {
        if name.starts_with(id.as_str()) && best.map(|b| id.len() > b.len()).unwrap_or(true) {
            best = Some(id);
        }
    }
    best.cloned().unwrap_or_else(|| "unassigned".to_string())
}

/// Run the migration if it has not run, using the machine's saved default
/// version. Returns `Report` even when nothing was done, so a caller can log
/// "nothing to migrate" in the same shape.
pub fn run(store: &mut Store, legacy: Option<&MinecraftDir>) -> Report {
    run_with(store, legacy, &crate::config::Config::load().version)
}

/// The same pass with the default version handed in, which is what makes it
/// testable: an old instance with nothing to say about its version files under
/// that default, and a test must not read whatever the real `launcher.json` on
/// this box happens to hold.
pub fn run_with(store: &mut Store, legacy: Option<&MinecraftDir>, machine_version: &str) -> Report {
    let mut report = Report::default();
    store.ensure().ok();
    let mut needs_instance_pass = !store.file().migrated;
    let needs_version_pass = !store.file().imported;

    // A folder is only a bucket if it holds instances and is not one: the name
    // collisions are the whole difficulty here, so check for the markers first.
    let children: Vec<PathBuf> = std::fs::read_dir(store.instances())
        .map(|entries| entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    if children.iter().any(|p| looks_like_instance(p)) {
        needs_instance_pass = true;
    }

    if needs_instance_pass {
        instance_pass(store, &children, machine_version, &mut report);
        store.mark_migrated();
    }

    if needs_version_pass {
        if let Some(mc) = legacy {
            match installed::import_from(store, mc) {
                Ok(plan) => report.import = Some(plan),
                Err(e) => report.notes.push(format!("could not import versions: {e}")),
            }
        } else {
            // Nothing to import from is still an answer: record it so the next
            // start does not go looking again.
            store.mark_imported();
        }
    }
    report
}

fn instance_pass(store: &Store, children: &[PathBuf], machine_version: &str, report: &mut Report) {
    let mc = store.minecraft();
    let installed_ids = mc.installed();

    // One pass over a snapshot, because a move changes what is under
    // `instances/` while the list being walked was taken before it.
    for dir in children {
        let name = match dir.file_name().map(|n| n.to_string_lossy().to_string()) {
            Some(name) => name,
            None => continue,
        };
        if !looks_like_instance(dir) {
            // Either already a version bucket, or something we must not touch.
            let holds_instances = std::fs::read_dir(dir)
                .map(|entries| entries.flatten().any(|e| e.path().is_dir() && looks_like_instance(&e.path())))
                .unwrap_or(false);
            if !holds_instances {
                report.untouched.push(name);
            }
            continue;
        }
        let version = version_for(dir, &name, machine_version, &installed_ids);
        match move_into(store, dir, &version, &name) {
            Ok(to) => report.moved.push((dir.clone(), to)),
            Err(e) => report.notes.push(format!("{name}: {e}")),
        }
    }
}

/// Move `dir` to `bucket/name`, through a staging folder so a bucket that is
/// also the folder's own name cannot nest a directory inside itself.
fn move_into(store: &Store, dir: &Path, version: &str, name: &str) -> Result<PathBuf, String> {
    if !store::is_safe_segment(name) {
        return Err(format!("{name} is not a usable instance name"));
    }
    let bucket = store.version_instances(version);
    let staging = bucket
        .parent()
        .map(|p| p.join(format!(".saturn-staging-{}", store::sanitize(name))))
        .ok_or_else(|| "no parent for the instances folder".to_string())?;
    let dest = bucket.join(store::sanitize(name));
    if dest.exists() {
        return Err(format!("{} already holds an instance called {name}", bucket.display()));
    }
    // Step 1: out of the way. Step 2: make the bucket. Step 3: into place.
    // The bucket is deliberately created only *after* the move, because when a
    // folder called `26.3` becomes `instances/26.3/26.3` the bucket path is the
    // very path being moved.
    std::fs::rename(dir, &staging).map_err(|e| format!("{}: {e}", dir.display()))?;
    std::fs::create_dir_all(&bucket).map_err(|e| format!("{}: {e}", bucket.display()))?;
    match std::fs::rename(&staging, &dest) {
        Ok(()) => Ok(dest),
        Err(e) => {
            // Put it back where it was found rather than leaving it staged.
            let _ = std::fs::rename(&staging, dir);
            Err(format!("{}: {e}", dest.display()))
        }
    }
}

/// Find an instance in whichever version bucket the migration filed it under,
/// so the machine's `instance` pointer can be aimed at a path that exists.
pub fn repoint_current_instance(store: &Store, old: &Path) -> Option<PathBuf> {
    let name = old.file_name()?.to_string_lossy().to_string();
    let entries = std::fs::read_dir(store.instances()).ok()?;
    for entry in entries.flatten() {
        let candidate = entry.path().join(&name);
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("saturn-migrate-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    /// An old flat instance: a folder with the game's marks on it.
    fn old_instance(store: &Store, name: &str) -> PathBuf {
        let dir = store.instances().join(name);
        std::fs::create_dir_all(dir.join("saves")).unwrap();
        std::fs::write(dir.join("options.txt"), "renderDistance:12").unwrap();
        dir
    }

    /// A version package on disk, so a folder name can be matched to a real version.
    fn package(store: &Store, id: &str) {
        std::fs::create_dir_all(store.version(id)).unwrap();
        std::fs::write(
            store.version(id).join(format!("{id}.json")),
            format!(r#"{{"id":"{id}","mainClass":"net.minecraft.client.main.Main","libraries":[]}}"#),
        )
        .unwrap();
    }

    #[test]
    fn a_flat_instance_with_no_version_hint_lands_in_unassigned() {
        let root = scratch("basic");
        let mut store = Store::with_root(&root);
        store.ensure().unwrap();
        old_instance(&store, "my play");
        let report = run_with(&mut store, None, "");
        assert_eq!(report.moved.len(), 1, "{:?}", report.untouched);
        assert!(store.instances().join("unassigned").join("my_play").is_dir());
        assert!(!store.instances().join("my play").exists());
        assert!(store.file().migrated);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn the_machine_default_is_used_when_nothing_names_the_version() {
        let root = scratch("default");
        let mut store = Store::with_root(&root);
        store.ensure().unwrap();
        old_instance(&store, "play");
        run_with(&mut store, None, "26.3");
        assert!(store.instances().join("26.3").join("play").is_dir());
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_folder_named_after_its_version_files_inside_it() {
        // The real shape of this machine's data: instances/26.3 holding a game,
        // which must become instances/26.3/26.3 rather than vanish or recurse.
        let root = scratch("collision");
        let mut store = Store::with_root(&root);
        store.ensure().unwrap();
        package(&store, "26.3");
        let dir = old_instance(&store, "26.3");
        let report = run_with(&mut store, None, "");
        assert_eq!(report.moved.len(), 1, "{:?}", report.notes);
        let nested = store.instances().join("26.3").join("26.3");
        assert!(nested.join("options.txt").is_file(), "{:?}", report.moved);
        assert!(!nested.join("26.3").exists(), "no self-nesting");
        // The old path survives only as the bucket, emptied of its game data.
        assert!(dir.is_dir() && !dir.join("options.txt").exists());
        // No staging litter left behind.
        assert!(std::fs::read_dir(store.instances())
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().starts_with(".saturn-staging")));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_dev_sibling_files_beside_its_version() {
        let root = scratch("dev");
        let mut store = Store::with_root(&root);
        store.ensure().unwrap();
        package(&store, "26.3");
        old_instance(&store, "26.3");
        old_instance(&store, "26.3-dev");
        let report = run_with(&mut store, None, "");
        assert!(
            report.moved.iter().all(|(_, to)| to.starts_with(store.instances().join("26.3"))),
            "{:?}",
            report.moved
        );
        assert!(store.instances().join("26.3").join("26.3").is_dir());
        assert!(store.instances().join("26.3").join("26.3-dev").is_dir());
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_profile_that_names_its_version_wins_over_everything_else() {
        let root = scratch("profile");
        let mut store = Store::with_root(&root);
        store.ensure().unwrap();
        let dir = old_instance(&store, "plaything");
        std::fs::write(dir.join(crate::config::Config::PROFILE), r#"{"version":"1.21.1"}"#).unwrap();
        run_with(&mut store, None, "26.3");
        assert!(store.instances().join("1.21.1").join("plaything").is_dir());
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn an_already_nested_layout_is_left_alone() {
        let root = scratch("nested");
        let mut store = Store::with_root(&root);
        store.ensure().unwrap();
        let in_place = store.instance("26.3", "Waffy_SMP");
        std::fs::create_dir_all(in_place.join("saves")).unwrap();
        std::fs::write(in_place.join("options.txt"), "x").unwrap();
        store.mark_migrated();
        store.mark_imported();
        let report = run_with(&mut store, None, "");
        assert!(report.moved.is_empty());
        assert!(in_place.join("options.txt").is_file());
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_run_twice_is_a_no_op() {
        let root = scratch("twice");
        let mut store = Store::with_root(&root);
        store.ensure().unwrap();
        old_instance(&store, "once");
        assert_eq!(run_with(&mut store, None, "").moved.len(), 1);
        let second = run_with(&mut store, None, "");
        assert!(second.moved.is_empty(), "the move must not repeat: {:?}", second.moved);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_folder_that_is_not_an_instance_is_reported_not_moved() {
        let root = scratch("stranger");
        let mut store = Store::with_root(&root);
        store.ensure().unwrap();
        std::fs::create_dir_all(store.instances().join("backups")).unwrap();
        std::fs::write(store.instances().join("backups").join("notes.txt"), "keep").unwrap();
        let report = run_with(&mut store, None, "");
        assert!(report.moved.is_empty());
        assert!(report.untouched.contains(&"backups".to_string()));
        assert!(store.instances().join("backups").join("notes.txt").is_file());
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn repointing_finds_the_instance_in_whichever_bucket_it_landed_in() {
        let root = scratch("repoint");
        let mut store = Store::with_root(&root);
        store.ensure().unwrap();
        package(&store, "26.3");
        let dir = old_instance(&store, "26.3");
        run_with(&mut store, None, "");
        let found = repoint_current_instance(&store, &dir).expect("found");
        assert_eq!(found, store.instances().join("26.3").join("26.3"));
        assert!(found.join("options.txt").is_file(), "the pointer must land on the game data");
        assert!(repoint_current_instance(&store, Path::new("X:\\nowhere")).is_none());
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn the_report_reads_as_lines_a_person_can_scan() {
        let root = scratch("lines");
        let mut store = Store::with_root(&root);
        store.ensure().unwrap();
        old_instance(&store, "26.3");
        let report = run_with(&mut store, None, "");
        let lines = report.lines();
        assert!(report.did_anything());
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("26.3"), "{lines:?}");
        std::fs::remove_dir_all(root).ok();
    }
}

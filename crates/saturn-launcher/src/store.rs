//! The Saturn store: one folder that owns everything the launcher makes.
//!
//! Three questions this layout answers by where it puts a file:
//!
//! * **What could I get?** `catalog/` holds the downloaded *lists* of versions
//!   and loaders. Nothing here is playable; it is the menu.
//! * **What do I have?** `versions/<id>/` holds one folder per installed version
//!   profile, with its JSON and its client jar. A version is a *package*: it is
//!   never written to while playing, so it can be shared by many instances and
//!   verified as a unit.
//! * **What have I made?** `instances/<version-id>/<name>/` holds the play data.
//!   Nesting under the version is what makes "each version has its own
//!   instances" true on disk rather than only in the UI.
//!
//! `cache/` is the one shared pool: libraries and assets are content-addressed,
//! so twenty instances of the same version cost one download. When a real
//! `.minecraft` already exists its `libraries` and `assets` are borrowed instead
//! of duplicating gigabytes — that pointer lives in `store.json`.
//!
//! Instance subfolders keep the names the game itself reads (`saves`, not
//! `worlds`), because the client is the one writing them while you play. The
//! friendly labels are in [`Content::label`] and nothing else.

use crate::version::MinecraftDir;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The store layout this build writes. Bump only when the shape changes, so a
/// newer folder is never read by an older launcher as if it were its own.
pub const LAYOUT: u32 = 2;

/// What kind of play content an instance holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content {
    Mods,
    Worlds,
    Servers,
    ResourcePacks,
    ShaderPacks,
    Config,
    Logs,
}

impl Content {
    /// The folder name the *game* expects. Never localise this: the client
    /// reads and writes it directly while playing.
    pub fn dir_name(self) -> &'static str {
        match self {
            Content::Mods => "mods",
            Content::Worlds => "saves",
            Content::Servers => "servers",
            Content::ResourcePacks => "resourcepacks",
            Content::ShaderPacks => "shaderpacks",
            Content::Config => "config",
            Content::Logs => "logs",
        }
    }

    /// What the UI calls it.
    pub fn label(self) -> &'static str {
        match self {
            Content::Mods => "Mods",
            Content::Worlds => "Worlds",
            Content::Servers => "Servers",
            Content::ResourcePacks => "Resource Packs",
            Content::ShaderPacks => "Shader Packs",
            Content::Config => "Config",
            Content::Logs => "Logs",
        }
    }

    /// The content worth offering to open, in the order a player looks for it.
    pub const ALL: [Content; 6] = [
        Content::Mods,
        Content::Worlds,
        Content::Servers,
        Content::ResourcePacks,
        Content::ShaderPacks,
        Content::Config,
    ];
}

/// The file that records which store shape is on disk and what it borrows.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StoreFile {
    pub layout: u32,
    /// A `.minecraft` root whose `libraries` and `assets` are reused instead of
    /// being copied under `cache/`. `None` means fully self-contained.
    pub shared_root: Option<PathBuf>,
    /// Set once the flat pre-layout-2 instance folders have been filed away.
    pub migrated: bool,
    /// Installed version profiles copied out of `.minecraft/versions`.
    pub imported: bool,
}

#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
    shared: Option<PathBuf>,
    file: StoreFile,
}

impl Store {
    /// The store at its default location, honouring `SATURN_HOME` for people who
    /// keep their games on another drive.
    pub fn open() -> Self {
        let root = match std::env::var_os("SATURN_HOME").filter(|v| !v.is_empty()) {
            Some(dir) => PathBuf::from(dir),
            None => crate::config_dir(),
        };
        Self::with_root(root)
    }

    pub fn with_root(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let file = std::fs::read_to_string(root.join("store.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<StoreFile>(&text).ok())
            .unwrap_or_default();
        let shared = file
            .shared_root
            .clone()
            .filter(|p| p.join("versions").is_dir() || p.is_dir());
        Self { root, shared, file }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn file(&self) -> &StoreFile {
        &self.file
    }

    // ---- the three areas --------------------------------------------------

    /// Downloadable: cached remote lists of versions and loader builds.
    pub fn catalog(&self) -> PathBuf {
        self.root.join("catalog")
    }

    /// Downloaded: one folder per installed version package.
    pub fn versions(&self) -> PathBuf {
        self.root.join("versions")
    }

    pub fn version(&self, id: &str) -> PathBuf {
        self.versions().join(id)
    }

    /// Play data, grouped by the version it runs against.
    pub fn instances(&self) -> PathBuf {
        self.root.join("instances")
    }

    pub fn version_instances(&self, version_id: &str) -> PathBuf {
        self.instances().join(sanitize(version_id))
    }

    pub fn instance(&self, version_id: &str, name: &str) -> PathBuf {
        self.version_instances(version_id).join(sanitize(name))
    }

    pub fn accounts(&self) -> PathBuf {
        self.root.join("accounts")
    }

    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }

    // ---- shared pools ----------------------------------------------------

    /// Where jars live. Borrowed from a real install when there is one, so a
    /// first launch of an already-played version downloads nothing.
    pub fn libraries(&self) -> PathBuf {
        match &self.shared {
            Some(root) => root.join("libraries"),
            None => self.root.join("cache").join("libraries"),
        }
    }

    pub fn assets(&self) -> PathBuf {
        match &self.shared {
            Some(root) => root.join("assets"),
            None => self.root.join("cache").join("assets"),
        }
    }

    /// True when libraries and assets come from another install.
    pub fn is_shared(&self) -> bool {
        self.shared.is_some()
    }

    pub fn shared_root(&self) -> Option<&Path> {
        self.shared.as_deref()
    }

    /// Point the pools at a `.minecraft` root, or at nothing to be
    /// self-contained. Takes effect immediately and is remembered.
    pub fn set_shared_root(&mut self, root: Option<PathBuf>) {
        self.shared = root.clone();
        self.file.shared_root = root;
        self.write_file();
    }

    /// A view of this store in the shape the version-reading code already
    /// speaks: a root plus its three pools.
    pub fn minecraft(&self) -> MinecraftDir {
        MinecraftDir::store(self.versions(), self.libraries(), self.assets())
    }

    // ---- lifecycle -------------------------------------------------------

    /// Create the folders a working store needs. Idempotent.
    ///
    /// The pools are deliberately not created here: `libraries` and `assets`
    /// may be borrowed from another install, and a migration decides that after
    /// this call — an empty `cache/` left beside a borrowed pool is litter that
    /// looks like a second copy of the game. Downloads create their own path.
    pub fn ensure(&self) -> Result<(), String> {
        for dir in [
            self.root.clone(),
            self.catalog(),
            self.versions(),
            self.instances(),
            self.accounts(),
            self.logs(),
        ] {
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        Ok(())
    }

    fn write_file(&self) {
        let mut file = self.file.clone();
        file.layout = LAYOUT;
        if let Ok(text) = serde_json::to_string_pretty(&file) {
            let path = self.root.join("store.json");
            if std::fs::create_dir_all(&self.root).is_ok() {
                let _ = std::fs::write(&path, text);
            }
        }
    }

    pub fn mark_migrated(&mut self) {
        self.file.migrated = true;
        self.write_file();
    }

    pub fn mark_imported(&mut self) {
        self.file.imported = true;
        self.write_file();
    }

    // ---- instance content ------------------------------------------------

    /// An instance's folder for one kind of content, created on demand so the
    /// UI can always offer to open it.
    pub fn content_in(instance: &Path, kind: Content) -> PathBuf {
        instance.join(kind.dir_name())
    }

    pub fn ensure_content(instance: &Path) -> Vec<PathBuf> {
        Content::ALL
            .iter()
            .map(|kind| {
                let dir = Self::content_in(instance, *kind);
                let _ = std::fs::create_dir_all(&dir);
                dir
            })
            .collect()
    }

    /// What one content folder holds, counted rather than listed: the store
    /// status line needs numbers without walking the whole tree.
    pub fn count_content(instance: &Path, kind: Content) -> usize {
        std::fs::read_dir(Self::content_in(instance, kind))
            .map(|entries| entries.flatten().count())
            .unwrap_or_default()
    }
}

/// A name that is safe as one path segment. Anything else is rewritten, not
/// refused: this guards a folder name, and a user typing `../x` means it as text.
///
/// Path separators split the name and `.` / `..` segments are dropped, so the
/// traversal shapes that a naive character filter would keep — `.._.._etc` —
/// cannot survive at all.
pub fn sanitize(name: &str) -> String {
    let segments: Vec<String> = name
        .split(['/', '\\', '\0'])
        .filter(|segment| {
            let trimmed = segment.trim();
            !trimmed.is_empty() && trimmed != "." && trimmed != ".."
        })
        .map(|segment| {
            segment
                .trim()
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                        c
                    } else {
                        '_'
                    }
                })
                .collect::<String>()
                .trim_matches('.')
                .to_string()
        })
        .filter(|segment| !segment.is_empty())
        .collect();
    let cleaned = segments.join("_");
    if cleaned.is_empty() {
        "unassigned".to_string()
    } else {
        cleaned.chars().take(64).collect()
    }
}

/// Refuse a version or instance name that would escape its parent when used as
/// a path segment. Separate from [`sanitize`] because the caller needs to know
/// it was refused, not to have the name quietly changed.
pub fn is_safe_segment(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && !name.contains('/')
        && !name.contains('\\')
        && name.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ')
        })
}

/// A JSON file as a value, or `None` when it is missing or malformed. Shared by
/// the store and the migration, which both have to read files that may be half
/// written by an older build.
pub(crate) fn read_json(path: &Path) -> Option<serde_json::Value> {
    std::fs::read_to_string(path).ok()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("saturn-store-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn the_three_areas_are_three_different_places() {
        let root = scratch("areas");
        let store = Store::with_root(&root);
        assert_ne!(store.catalog(), store.versions());
        assert_ne!(store.versions(), store.instances());
        assert_eq!(store.version("26.3").file_name().unwrap(), "26.3");
        assert!(store.instance("26.3", "Waffy SMP").is_absolute());
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn instances_are_nested_under_their_version() {
        let root = scratch("nest");
        let store = Store::with_root(&root);
        assert!(store
            .instance("1.21.1", "modded")
            .starts_with(store.version_instances("1.21.1")));
        assert_ne!(store.version_instances("1.21.1"), store.version_instances("26.3"));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn sharing_a_minecraft_avoids_a_second_library_pool() {
        let root = scratch("shared");
        let mc = scratch("shared-mc");
        std::fs::create_dir_all(mc.join("versions")).unwrap();
        let mut store = Store::with_root(&root);
        assert_eq!(store.libraries(), root.join("cache").join("libraries"));
        store.set_shared_root(Some(mc.clone()));
        assert_eq!(store.libraries(), mc.join("libraries"));
        assert_eq!(store.assets(), mc.join("assets"));
        assert!(store.is_shared());
        // Re-opening reads the same answer from disk.
        let again = Store::with_root(&root);
        assert_eq!(again.libraries(), mc.join("libraries"));
        std::fs::remove_dir_all(root).ok();
        std::fs::remove_dir_all(mc).ok();
    }

    #[test]
    fn content_uses_what_the_game_reads() {
        assert_eq!(Content::Worlds.dir_name(), "saves");
        assert_eq!(Content::Worlds.label(), "Worlds");
        assert_eq!(Content::Mods.dir_name(), "mods");
        assert_eq!(Content::ResourcePacks.dir_name(), "resourcepacks");
        assert_eq!(Content::ShaderPacks.dir_name(), "shaderpacks");
    }

    #[test]
    fn ensure_makes_the_folders_and_counting_sees_them() {
        let root = scratch("ensure");
        let store = Store::with_root(&root);
        store.ensure().unwrap();
        assert!(store.catalog().is_dir());
        assert!(store.versions().is_dir());
        let instance = store.instance("26.3", "first");
        std::fs::create_dir_all(&instance).unwrap();
        Store::ensure_content(&instance);
        assert!(instance.join("saves").is_dir());
        assert!(instance.join("shaderpacks").is_dir());
        assert_eq!(Store::count_content(&instance, Content::Worlds), 0);
        std::fs::create_dir_all(instance.join("saves/one")).unwrap();
        assert_eq!(Store::count_content(&instance, Content::Worlds), 1);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn traversal_names_are_refused_or_neutralised() {
        assert!(!is_safe_segment("../elsewhere"));
        assert!(!is_safe_segment("a/b"));
        assert!(!is_safe_segment(""));
        assert!(is_safe_segment("Waffy 26.3"));
        assert_eq!(sanitize("../../etc"), "etc");
        assert_eq!(sanitize("  "), "unassigned");
        assert_eq!(sanitize("a/b"), "a_b");
        std::fs::remove_dir_all(scratch("unused")).ok();
    }

    #[test]
    fn a_store_view_reports_its_three_pools() {
        let root = scratch("view");
        let store = Store::with_root(&root);
        let mc = store.minecraft();
        assert_eq!(mc.versions_dir(), root.join("versions"));
        assert_eq!(mc.libraries_dir(), root.join("cache").join("libraries"));
        assert_eq!(mc.assets_dir(), root.join("cache").join("assets"));
        std::fs::remove_dir_all(root).ok();
    }
}

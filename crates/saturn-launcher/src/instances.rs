//! Instances: one play folder per profile, filed under the version it runs.
//!
//! An instance is the *only* thing in this launcher that a player writes to
//! while playing, so two rules shape this module:
//!
//! * **It owns its content.** `mods/`, `saves/`, `resourcepacks/`,
//!   `shaderpacks/`, `config/` and `logs/` are all inside the instance, so
//!   turning a mod on for one profile cannot reach another. Folder names are
//!   the game's own, not ours — the client writes them directly.
//! * **It belongs to exactly one version.** The path is
//!   `instances/<version>/<name>`, which is what makes "each version has its
//!   own instances" a fact on disk. The version is also recorded in
//!   `saturn-instance.json`, so the binding survives a folder being moved by
//!   hand and a rename does not lose it.
//!
//! Deleting a version therefore refuses while instances still point at it, and
//! copying an instance copies its play data and nothing else — libraries and
//! assets are shared by the version, not the profile.

use crate::store::{Content, Store};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The file that makes a folder an instance and says what it runs.
pub const BINDING: &'static str = "saturn-instance.json";

/// What a play folder is bound to. Deliberately small: settings a player tunes
/// live belong in `saturn-profile.json`, not here.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Binding {
    pub name: String,
    pub version: String,
    /// `Loader::label()`, kept as text so an instance still reads after a build
    /// that knows a new loader.
    pub loader: String,
    /// The account this profile plays as. `None` means whatever is selected.
    pub account: Option<String>,
    /// A server to join on launch, so "my SMP" survives a restart.
    pub server: Option<String>,
    pub created: Option<String>,
    pub notes: String,
}

/// An instance as the UI needs to see it.
#[derive(Debug, Clone)]
pub struct Instance {
    pub name: String,
    pub version: String,
    pub path: PathBuf,
    pub binding: Binding,
    /// Newest shallow activity marker; listing never walks saved worlds.
    pub last_played: Option<SystemTime>,
    /// Lower-bound size from immediate files, not a recursive disk-usage total.
    pub size_mb: u64,
    /// How many settings this profile sets for itself. Zero means it inherits
    /// everything and only differs in its content.
    pub overrides: usize,
    /// Content counts in [`Content::ALL`] order, for a row that says what is in
    /// here without the UI walking five folders per frame.
    pub counts: Vec<usize>,
}

impl Instance {
    pub fn count(&self, kind: Content) -> usize {
        Content::ALL
            .iter()
            .position(|k| *k == kind)
            .and_then(|i| self.counts.get(i).copied())
            .unwrap_or(0)
    }

    pub fn worlds(&self) -> usize {
        self.count(Content::Worlds)
    }

    pub fn mods(&self) -> usize {
        self.count(Content::Mods)
    }

    /// One line for a list row, in the order a player cares about it.
    pub fn subtitle(&self) -> String {
        let mut bits = Vec::new();
        if self.mods() > 0 {
            bits.push(format!("{} mods", self.mods()));
        }
        if self.worlds() > 0 {
            bits.push(format!("{} worlds", self.worlds()));
        }
        if self.count(Content::ShaderPacks) > 0 {
            bits.push(format!("{} shaders", self.count(Content::ShaderPacks)));
        }
        if self.count(Content::ResourcePacks) > 0 {
            bits.push(format!("{} packs", self.count(Content::ResourcePacks)));
        }
        if bits.is_empty() {
            bits.push("empty".to_string());
        }
        bits.push(age_label(self.last_played));
        bits.join(" · ")
    }
}

fn override_count(dir: &Path) -> usize {
    crate::config::Config::profile_keys(dir).len()
}

/// Read a binding without traversing links. Legacy folders may have no binding.
pub fn read_binding(dir: &Path) -> Binding {
    let path = dir.join(BINDING);
    let mut binding = reject_links(&path)
        .ok()
        .and_then(|_| crate::store::read_json(&path))
        .and_then(|value| serde_json::from_value::<Binding>(value).ok())
        .unwrap_or_default();
    if binding.name.is_empty() {
        binding.name = dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
    }
    binding
}

pub fn write_binding(dir: &Path, binding: &Binding) -> Result<PathBuf, String> {
    validate(&binding.name)?;
    if !binding.version.is_empty() {
        validate_version(&binding.version)?;
    }
    require_directory(dir)?;
    let path = dir.join(BINDING);
    let value = serde_json::to_value(binding).map_err(|e| e.to_string())?;
    crate::config::write_json_atomic(&path, &value)?;
    Ok(path)
}

/// The version a folder is filed under, for instances that predate the binding
/// file. The bucket name is the answer; the binding, when present, wins.
fn bucket_version(dir: &Path) -> String {
    dir.parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "unassigned".to_string())
}

pub fn validate(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    let base = trimmed.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.as_bytes()[3].is_ascii_digit());
    if !crate::store::is_safe_segment(trimmed) || trimmed.ends_with('.') || reserved {
        return Err(
            "Use 1-64 letters, numbers, spaces, dashes, underscores or dots for the profile name."
                .into(),
        );
    }
    Ok(trimmed.to_string())
}

/// Reject both symbolic links and Windows junction/reparse points on a path.
pub(crate) fn reject_links(path: &Path) -> Result<(), String> {
    for ancestor in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        match std::fs::symlink_metadata(ancestor) {
            Ok(meta) => {
                if is_link(&meta) {
                    return Err(format!(
                        "Refusing a linked profile path: {}",
                        ancestor.display()
                    ));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", ancestor.display())),
        }
    }
    Ok(())
}

fn validate_version(version: &str) -> Result<String, String> {
    validate(version).map_err(|_| "pick a version with a safe, nonempty folder name".into())
}

fn is_link(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_type().is_symlink() || meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn require_directory(path: &Path) -> Result<(), String> {
    reject_links(path)?;
    let meta = std::fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_dir() || is_link(&meta) {
        return Err(format!("{} is not an ordinary directory", path.display()));
    }
    Ok(())
}

fn ensure_child_directory(parent: &Path, child: &Path, create: bool) -> Result<(), String> {
    require_directory(parent)?;
    if child.parent() != Some(parent) {
        return Err(format!(
            "{} is not directly inside {}",
            child.display(),
            parent.display()
        ));
    }
    reject_links(child)?;
    if create {
        match std::fs::create_dir(child) {
            Ok(()) => (),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(format!("{}: {error}", child.display())),
        }
    }
    require_directory(child)?;
    let canonical_parent = std::fs::canonicalize(parent).map_err(|e| e.to_string())?;
    let canonical_child = std::fs::canonicalize(child).map_err(|e| e.to_string())?;
    if canonical_child.parent() != Some(canonical_parent.as_path()) {
        return Err(format!("{} leaves its managed root", child.display()));
    }
    Ok(())
}

fn managed_instances(store: &Store, create: bool) -> Result<PathBuf, String> {
    reject_links(store.root())?;
    if create {
        std::fs::create_dir_all(store.root())
            .map_err(|e| format!("{}: {e}", store.root().display()))?;
    }
    let root = store.instances();
    ensure_child_directory(store.root(), &root, create)?;
    Ok(root)
}

fn managed_bucket(store: &Store, version: &str, create: bool) -> Result<PathBuf, String> {
    validate_version(version)?;
    let root = managed_instances(store, create)?;
    let bucket = store.version_instances(version);
    ensure_child_directory(&root, &bucket, create)?;
    if looks_like_instance(&bucket) {
        return Err(format!(
            "{} is a legacy profile, not a version bucket",
            bucket.display()
        ));
    }
    Ok(bucket)
}

fn ensure_available(parent: &Path, dest: &Path) -> Result<(), String> {
    require_directory(parent)?;
    if dest.parent() != Some(parent) {
        return Err("destination is not directly inside its managed parent".into());
    }
    reject_links(dest)?;
    let desired = dest
        .file_name()
        .ok_or("destination needs a name")?
        .to_string_lossy();
    for entry in std::fs::read_dir(parent).map_err(|e| format!("{}: {e}", parent.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(&desired)
        {
            return Err(format!("{} already exists", dest.display()));
        }
    }
    Ok(())
}

fn unique_directory(parent: &Path, prefix: &str) -> Result<PathBuf, String> {
    require_directory(parent)?;
    for _ in 0..32 {
        let stamp = SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let id = DIRECTORY_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = parent.join(format!("{prefix}-{}-{stamp}-{id}", std::process::id()));
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("{}: {error}", path.display())),
        }
    }
    Err("could not reserve an unused profile directory".into())
}

fn managed_source(store: &Store, version: &str, name: &str) -> Result<PathBuf, String> {
    validate_version(version)?;
    validate(name)?;
    let root = managed_instances(store, false)?;
    let expected = store.instance(version, name);
    reject_links(&expected)?;
    let clean = crate::store::sanitize(name);
    let candidates: Vec<_> = discover_paths(store)
        .into_iter()
        .filter(|path| {
            let binding = read_binding(path);
            let folder = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let matches_name = binding.name == name || folder == name || folder == clean;
            matches_name && version_for_path(path, &root, &binding) == version
        })
        .collect();
    match candidates.as_slice() {
        [source] => {
            let relative = source.strip_prefix(&root).map_err(|e| e.to_string())?;
            if !(1..=2).contains(&relative.components().count()) {
                return Err("profile is outside the managed layout".into());
            }
            require_directory(source)?;
            let canonical_root = std::fs::canonicalize(&root).map_err(|e| e.to_string())?;
            let canonical = std::fs::canonicalize(source).map_err(|e| e.to_string())?;
            if canonical == canonical_root || !canonical.starts_with(&canonical_root) {
                return Err("profile resolves outside the managed root".into());
            }
            Ok(source.clone())
        }
        [] => Err(format!(
            "no recognized managed profile {name} for version {version}"
        )),
        _ => Err(format!(
            "more than one managed profile matches {name}; resolve the ambiguous names first"
        )),
    }
}

struct IdentityUpdate {
    old_binding: Option<Vec<u8>>,
    old_profile: Option<Vec<u8>>,
    binding: serde_json::Value,
    profile: serde_json::Value,
}

impl IdentityUpdate {
    fn prepare(source: &Path, dest: &Path, version: &str, name: &str) -> Result<Self, String> {
        let binding_path = source.join(BINDING);
        let profile_path = source.join(crate::config::Config::PROFILE);
        let mut binding = crate::config::read_object_for_write(&binding_path)?;
        let mut profile = crate::config::read_object_for_write(&profile_path)?;
        binding.insert("name".into(), serde_json::json!(name));
        binding.insert("version".into(), serde_json::json!(version));
        profile.insert("instance".into(), serde_json::json!(dest));
        profile.insert("version".into(), serde_json::json!(version));
        if profile
            .get("gameDir")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|path| Path::new(path) == source)
        {
            profile.insert("gameDir".into(), serde_json::json!(dest));
        }
        Ok(Self {
            old_binding: read_optional_file(&binding_path)?,
            old_profile: read_optional_file(&profile_path)?,
            binding: serde_json::Value::Object(binding),
            profile: serde_json::Value::Object(profile),
        })
    }

    fn apply(&self, dir: &Path) -> Result<(), String> {
        crate::config::write_json_atomic(&dir.join(crate::config::Config::PROFILE), &self.profile)?;
        crate::config::write_json_atomic(&dir.join(BINDING), &self.binding)
    }

    fn restore(&self, dir: &Path) -> Result<(), String> {
        let mut failures = Vec::new();
        for (name, bytes) in [
            (BINDING, &self.old_binding),
            (crate::config::Config::PROFILE, &self.old_profile),
        ] {
            let path = dir.join(name);
            let result = match bytes {
                Some(bytes) => crate::config::write_bytes_atomic(&path, bytes),
                None => match std::fs::remove_file(&path) {
                    Ok(()) => Ok(()),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(error) => Err(format!("{}: {error}", path.display())),
                },
            };
            if let Err(error) = result {
                failures.push(error);
            }
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("; "))
        }
    }
}

fn read_optional_file(path: &Path) -> Result<Option<Vec<u8>>, String> {
    reject_links(path)?;
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

fn move_profile(source: &Path, dest: &Path, version: &str, name: &str) -> Result<PathBuf, String> {
    let identity = IdentityUpdate::prepare(source, dest, version, name)?;
    std::fs::rename(source, dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    if let Err(error) = identity.apply(dest) {
        let restored = identity.restore(dest);
        let rolled_back = std::fs::rename(dest, source);
        return Err(match (restored, rolled_back) {
            (Ok(()), Ok(())) => {
                format!("{error}; original profile restored at {}", source.display())
            }
            (restored, moved) => format!(
                "{error}; rollback could not fully finish (metadata: {restored:?}, folder: {moved:?}); play data remains at {} or {}",
                source.display(),
                dest.display()
            ),
        });
    }
    Ok(dest.to_path_buf())
}

static PROFILE_OPERATIONS: std::sync::Mutex<()> = std::sync::Mutex::new(());
static DIRECTORY_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Publish only after every content folder and both identity files are ready.
pub fn create(store: &Store, version: &str, name: &str) -> Result<PathBuf, String> {
    let _guard = PROFILE_OPERATIONS
        .lock()
        .map_err(|_| "profile operation lock is unavailable".to_string())?;
    let name = validate(name)?;
    let version = validate_version(version)?;
    let bucket = managed_bucket(store, &version, true)?;
    let dest = store.instance(&version, &name);
    ensure_available(&bucket, &dest)?;
    let stage = unique_directory(&bucket, ".saturn-create")?;
    let result = (|| {
        for kind in Content::ALL {
            let path = stage.join(kind.dir_name());
            std::fs::create_dir(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        let binding = Binding {
            name,
            version: version.clone(),
            created: Some(chrono_stamp()),
            ..Binding::default()
        };
        write_binding(&stage, &binding)?;
        crate::config::write_json_atomic(
            &stage.join(crate::config::Config::PROFILE),
            &serde_json::json!({"instance": dest, "version": version}),
        )?;
        ensure_available(&bucket, &dest)?;
        std::fs::rename(&stage, &dest).map_err(|e| format!("{}: {e}", dest.display()))
    })();
    result.map_err(|e| format!("{e}; unfinished profile retained at {}", stage.display()))?;
    Ok(dest)
}

/// Rename without changing inherited settings. The caller updates selection.
pub fn rename(store: &Store, version: &str, from: &str, to: &str) -> Result<PathBuf, String> {
    let _guard = PROFILE_OPERATIONS
        .lock()
        .map_err(|_| "profile operation lock is unavailable".to_string())?;
    let version = validate_version(version)?;
    let from = validate(from)?;
    let to = validate(to)?;
    let source = managed_source(store, &version, &from)?;
    let bucket = managed_bucket(store, &version, true)?;
    let dest = store.instance(&version, &to);
    ensure_available(&bucket, &dest)?;
    move_profile(&source, &dest, &version, &to)
}

/// Copy independent play data, excluding regenerable root logs and natives.
/// Links are refused, never followed. Failed copies are not published.
pub fn copy(store: &Store, version: &str, from: &str, to: &str) -> Result<PathBuf, String> {
    let _guard = PROFILE_OPERATIONS
        .lock()
        .map_err(|_| "profile operation lock is unavailable".to_string())?;
    let version = validate_version(version)?;
    let from = validate(from)?;
    let to = validate(to)?;
    let source = managed_source(store, &version, &from)?;
    let bucket = managed_bucket(store, &version, true)?;
    let dest = store.instance(&version, &to);
    ensure_available(&bucket, &dest)?;
    if dest.starts_with(&source) {
        return Err("cannot copy a profile into itself".into());
    }
    let identity = IdentityUpdate::prepare(&source, &dest, &version, &to)?;
    let stage = unique_directory(&bucket, ".saturn-copy")?;
    let result = (|| {
        copy_tree(&source, &stage, 0)?;
        identity.apply(&stage)?;
        ensure_available(&bucket, &dest)?;
        std::fs::rename(&stage, &dest).map_err(|e| format!("{}: {e}", dest.display()))
    })();
    result.map_err(|e| {
        format!(
            "{e}; source is unchanged, unfinished copy retained at {}",
            stage.display()
        )
    })?;
    Ok(dest)
}

/// Reversibly move a recognized managed profile; never purge user play data.
/// Returns `<deleted-profiles>/<unique>/profile`, with a sibling manifest.json.
/// Running-profile checks and clearing the current selection belong to callers.
pub fn archive(store: &Store, version: &str, name: &str) -> Result<PathBuf, String> {
    let _guard = PROFILE_OPERATIONS
        .lock()
        .map_err(|_| "profile operation lock is unavailable".to_string())?;
    let version = validate_version(version)?;
    let name = validate(name)?;
    let source = managed_source(store, &version, &name)?;
    let archive_root = store.root().join("deleted-profiles");
    ensure_child_directory(store.root(), &archive_root, true)?;
    let prefix = format!(
        "{}-{}",
        crate::store::sanitize(&version),
        crate::store::sanitize(&name)
    );
    let container = unique_directory(&archive_root, &prefix)?;
    let dest = container.join("profile");
    let manifest = serde_json::json!({
        "formatVersion": 1,
        "name": read_binding(&source).name,
        "version": version,
        "originalPath": source,
        "originalRelativePath": source.strip_prefix(store.root()).map_err(|e| e.to_string())?,
        "archivedAt": chrono_stamp(),
        "profilePath": "profile"
    });
    let manifest_path = container.join("manifest.json");
    if let Err(error) = crate::config::write_json_atomic(&manifest_path, &manifest) {
        let _ = std::fs::remove_dir(&container);
        return Err(format!("{error}; source remains at {}", source.display()));
    }
    require_directory(&source)?;
    ensure_available(&container, &dest)?;
    if let Err(error) = std::fs::rename(&source, &dest) {
        let _ = std::fs::remove_file(&manifest_path);
        let _ = std::fs::remove_dir(&container);
        return Err(format!(
            "could not archive {}: {error}; source was not removed",
            source.display()
        ));
    }
    Ok(dest)
}

/// Kept for CLI compatibility; deletion is now reversible archival.
pub fn remove(store: &Store, version: &str, name: &str) -> Result<(), String> {
    archive(store, version, name).map(|_| ())
}

/// Move to another version with play data and sparse overrides intact.
pub fn set_version(
    store: &Store,
    from_version: &str,
    name: &str,
    to_version: &str,
) -> Result<PathBuf, String> {
    let _guard = PROFILE_OPERATIONS
        .lock()
        .map_err(|_| "profile operation lock is unavailable".to_string())?;
    let from_version = validate_version(from_version)?;
    let to_version = validate_version(to_version)?;
    let name = validate(name)?;
    let source = managed_source(store, &from_version, &name)?;
    let bucket = managed_bucket(store, &to_version, true)?;
    let dest = store.instance(&to_version, &name);
    ensure_available(&bucket, &dest)?;
    let display_name = read_binding(&source).name;
    move_profile(&source, &dest, &to_version, &display_name)
}

fn ordinary_children(dir: &Path) -> Vec<PathBuf> {
    if require_directory(dir).is_err() {
        return Vec::new();
    }
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                return None;
            }
            let meta = std::fs::symlink_metadata(entry.path()).ok()?;
            (meta.is_dir() && !is_link(&meta)).then(|| entry.path())
        })
        .collect()
}

/// Exactly two known levels: flat legacy profiles or version/name profiles.
fn discover_paths(store: &Store) -> Vec<PathBuf> {
    let Ok(root) = managed_instances(store, false) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for child in ordinary_children(&root) {
        if looks_like_instance(&child) {
            out.push(child);
        } else {
            out.extend(
                ordinary_children(&child)
                    .into_iter()
                    .filter(|path| looks_like_instance(path)),
            );
        }
    }
    out
}

fn regular_file(path: &Path) -> Option<std::fs::Metadata> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    (meta.is_file() && !is_link(&meta)).then_some(meta)
}

fn looks_like_instance(dir: &Path) -> bool {
    [
        "options.txt",
        crate::config::Config::PROFILE,
        BINDING,
        "saturn-graphics.txt",
    ]
    .iter()
    .any(|name| regular_file(&dir.join(name)).is_some())
        || [
            "saves",
            "mods",
            "logs",
            "resourcepacks",
            "shaderpacks",
            "config",
        ]
        .iter()
        .any(|name| {
            let child = dir.join(name);
            std::fs::symlink_metadata(&child).is_ok_and(|m| m.is_dir() && !is_link(&m))
                && regular_file(&child.join(BINDING)).is_none()
                && regular_file(&child.join(crate::config::Config::PROFILE)).is_none()
        })
}

pub fn is_instance(dir: &Path) -> bool {
    require_directory(dir).is_ok() && looks_like_instance(dir)
}

fn version_for_path(path: &Path, instances: &Path, binding: &Binding) -> String {
    if !binding.version.is_empty() {
        return binding.version.clone();
    }
    if path.parent() != Some(instances) {
        return bucket_version(path);
    }
    crate::config::read_object_for_write(&path.join(crate::config::Config::PROFILE))
        .ok()
        .and_then(|map| {
            map.get("version")
                .and_then(serde_json::Value::as_str)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if name.as_bytes().first().is_some_and(u8::is_ascii_digit) {
                name
            } else {
                "unassigned".into()
            }
        })
}

fn instance_row(path: PathBuf, root: &Path) -> Instance {
    let binding = read_binding(&path);
    let version = version_for_path(&path, root, &binding);
    let mut bytes = 0u64;
    if let Ok(entries) = std::fs::read_dir(&path) {
        for entry in entries.flatten() {
            if let Some(meta) = regular_file(&entry.path()) {
                bytes = bytes.saturating_add(meta.len());
            }
        }
    }
    let counts = Content::ALL
        .iter()
        .map(|kind| {
            let content = path.join(kind.dir_name());
            if require_directory(&content).is_err() {
                return 0;
            }
            let mut count = 0;
            if let Ok(entries) = std::fs::read_dir(content) {
                for entry in entries.flatten() {
                    let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
                        continue;
                    };
                    if !is_link(&meta) && (meta.is_dir() || meta.is_file()) {
                        count += 1;
                        if meta.is_file() {
                            bytes = bytes.saturating_add(meta.len());
                        }
                    }
                }
            }
            count
        })
        .collect();
    let mut last_played = [
        "options.txt",
        "optionsof.txt",
        "saturn-graphics.txt",
        "servers.dat",
    ]
    .iter()
    .filter_map(|name| regular_file(&path.join(name)).and_then(|m| m.modified().ok()))
    .max();
    let logs = path.join("logs");
    if require_directory(&logs).is_ok() {
        if let Some(time) = regular_file(&logs.join("latest.log")).and_then(|m| m.modified().ok()) {
            last_played = Some(last_played.map_or(time, |previous| previous.max(time)));
        }
    }
    Instance {
        name: binding.name.clone(),
        version,
        size_mb: bytes / 1_048_576,
        last_played,
        overrides: override_count(&path),
        counts,
        binding,
        path,
    }
}

/// Instances bound to one version, including recognized flat legacy profiles.
pub fn list_for(store: &Store, version: &str) -> Vec<Instance> {
    let Ok(version) = validate_version(version) else {
        return Vec::new();
    };
    let root = store.instances();
    let mut out: Vec<_> = discover_paths(store)
        .into_iter()
        .filter(|path| version_for_path(path, &root, &read_binding(path)) == version)
        .map(|path| instance_row(path, &root))
        .collect();
    out.sort_by(|a, b| {
        b.last_played
            .cmp(&a.last_played)
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

/// Shallow discovery and one count per content folder; never scan world trees.
pub fn list_all(store: &Store) -> Vec<Instance> {
    let root = store.instances();
    let mut out: Vec<_> = discover_paths(store)
        .into_iter()
        .map(|path| instance_row(path, &root))
        .collect();
    out.sort_by(|a, b| {
        b.last_played
            .cmp(&a.last_played)
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

fn copy_tree(from: &Path, to: &Path, depth: usize) -> Result<(), String> {
    use std::io::Write;
    if depth > 64 {
        return Err(format!(
            "{} exceeds the supported copy depth",
            from.display()
        ));
    }
    require_directory(from)?;
    require_directory(to)?;
    let entries = std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("{}: {e}", from.display()))?;
        let src = entry.path();
        let dest = to.join(entry.file_name());
        let meta =
            std::fs::symlink_metadata(&src).map_err(|e| format!("{}: {e}", src.display()))?;
        if is_link(&meta) {
            return Err(format!("refusing to copy linked content {}", src.display()));
        }
        let name = entry.file_name();
        if depth == 0
            && meta.is_dir()
            && (name.to_string_lossy().eq_ignore_ascii_case("logs")
                || name.to_string_lossy().eq_ignore_ascii_case("natives"))
        {
            continue;
        }
        if meta.is_dir() {
            std::fs::create_dir(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
            copy_tree(&src, &dest, depth + 1)?;
        } else if meta.is_file() {
            let mut input =
                std::fs::File::open(&src).map_err(|e| format!("{}: {e}", src.display()))?;
            let mut output = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&dest)
                .map_err(|e| format!("{}: {e}", dest.display()))?;
            std::io::copy(&mut input, &mut output)
                .and_then(|_| output.flush())
                .map_err(|e| format!("{}: {e}", dest.display()))?;
        } else {
            return Err(format!(
                "{} is not an ordinary file or directory",
                src.display()
            ));
        }
    }
    Ok(())
}

/// A coarse "now" for the binding file. Written once at creation; the UI sorts
/// by the folder's own timestamps, so second precision is enough and no date
/// crate is worth carrying for this.
fn chrono_stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

/// A short human stamp for the instances list.
pub fn age_label(when: Option<SystemTime>) -> String {
    let Some(when) = when else {
        return "never".to_string();
    };
    let Ok(elapsed) = when.elapsed() else {
        return "unknown".to_string();
    };
    let mins = elapsed.as_secs() / 60;
    if mins < 1 {
        "just now".to_string()
    } else if mins < 60 {
        format!("{mins} min ago")
    } else if mins < 60 * 24 {
        format!("{} h ago", mins / 60)
    } else {
        format!("{} d ago", mins / (60 * 24))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> (Store, PathBuf) {
        let stamp = SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let id = DIRECTORY_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!(
            "saturn-instance-{tag}-{}-{stamp}-{id}",
            std::process::id()
        ));
        std::fs::create_dir(&p).unwrap();
        let store = Store::with_root(&p);
        store.ensure().unwrap();
        (store, p)
    }

    #[test]
    fn creating_an_instance_makes_its_content_and_its_binding() {
        let (store, root) = scratch("create");
        let dir = create(&store, "1.21.1", "Waffy SMP").unwrap();
        assert_eq!(dir, store.instance("1.21.1", "Waffy_SMP"));
        for kind in Content::ALL {
            assert!(
                dir.join(kind.dir_name()).is_dir(),
                "{} missing",
                kind.dir_name()
            );
        }
        let binding = read_binding(&dir);
        assert_eq!(binding.version, "1.21.1");
        // The folder is sanitized for the filesystem; the name the player typed
        // keeps its space, because that is what they will read in the sidebar.
        assert_eq!(binding.name, "Waffy SMP");
        // The game's own names, not our labels.
        assert!(dir.join("saves").is_dir() && !dir.join("worlds").exists());
        assert!(dir.join("shaderpacks").is_dir());
        assert!(!root.join("cache").exists());
        let row = list_for(&store, "1.21.1").remove(0);
        assert_eq!(row.name, "Waffy SMP");
        assert_eq!(row.path, dir);
        // Never played is not "just now".
        assert_eq!(row.last_played, None);
    }

    #[test]
    fn names_are_restricted_to_what_is_safe_as_a_folder() {
        let (store, _) = scratch("names");
        assert_eq!(validate("  Waffy 26.3  ").unwrap(), "Waffy 26.3");
        assert!(validate("").is_err());
        assert!(validate("../escape").is_err());
        assert!(validate("a/b").is_err());
        assert!(validate(".hidden").is_err());
        assert!(validate("x".repeat(70).as_str()).is_err());
        // A version is not optional: the path is built from it.
        assert!(create(&store, "", "orphan").is_err());
    }

    #[test]
    fn instances_are_scoped_to_their_version() {
        let (store, _) = scratch("scope");
        create(&store, "1.21.1", "old SMP").unwrap();
        create(&store, "26.3", "new SMP").unwrap();
        create(&store, "26.3", "other").unwrap();
        assert_eq!(list_for(&store, "1.21.1").len(), 1);
        assert_eq!(list_for(&store, "26.3").len(), 2);
        assert_eq!(list_all(&store).len(), 3);
        // Two versions may hold the same name: they are different games.
        create(&store, "1.21.1", "new SMP").unwrap();
        assert!(store.instance("1.21.1", "new_SMP").is_dir());
        assert!(store.instance("26.3", "new_SMP").is_dir());
    }

    #[test]
    fn the_same_name_in_one_version_is_refused_not_clobbered() {
        let (store, _) = scratch("dupes");
        let first = create(&store, "26.3", "SMP").unwrap();
        std::fs::write(first.join("options.txt"), "mine").unwrap();
        assert!(create(&store, "26.3", "SMP").is_err());
        assert_eq!(
            std::fs::read_to_string(first.join("options.txt")).unwrap(),
            "mine"
        );
    }

    #[test]
    fn content_counts_read_the_folders_the_game_writes() {
        let (store, _) = scratch("counts");
        let dir = create(&store, "26.3", "SMP").unwrap();
        let row = list_for(&store, "26.3").remove(0);
        assert_eq!(row.worlds(), 0);
        assert_eq!(row.subtitle(), "empty · never");
        std::fs::create_dir_all(dir.join("saves/world one")).unwrap();
        std::fs::create_dir_all(dir.join("mods")).unwrap();
        std::fs::write(dir.join("mods/x.jar"), b"x").unwrap();
        std::fs::write(dir.join("shaderpacks/complementary.zip"), b"x").unwrap();
        let row = list_for(&store, "26.3").remove(0);
        assert_eq!(row.worlds(), 1);
        assert_eq!(row.mods(), 1);
        assert_eq!(row.count(Content::ShaderPacks), 1);
        assert!(
            row.subtitle().contains("1 mods")
                && row.subtitle().contains("1 worlds")
                && row.subtitle().contains("1 shaders"),
            "{}",
            row.subtitle()
        );
        assert_eq!(row.version, "26.3");
    }

    #[test]
    fn rename_keeps_the_data_and_updates_the_binding() {
        let (store, _) = scratch("rename");
        let dir = create(&store, "26.3", "before").unwrap();
        std::fs::write(dir.join("saves/keep.txt"), "data").unwrap();
        let moved = rename(&store, "26.3", "before", "after").unwrap();
        assert!(moved.join("saves/keep.txt").is_file());
        assert!(!dir.exists());
        assert_eq!(read_binding(&moved).name, "after");
        assert_eq!(read_binding(&moved).version, "26.3");
        assert!(rename(&store, "26.3", "after", "../out").is_err());
    }

    #[test]
    fn copy_duplicates_play_data_into_a_new_instance() {
        let (store, _) = scratch("copy");
        let dir = create(&store, "26.3", "source").unwrap();
        std::fs::write(dir.join("saves/world.dat"), "world").unwrap();
        std::fs::write(dir.join("mods/mod.jar"), "mod").unwrap();
        let clone = copy(&store, "26.3", "source", "clone").unwrap();
        assert_eq!(
            std::fs::read_to_string(clone.join("saves/world.dat")).unwrap(),
            "world"
        );
        assert!(clone.join("mods/mod.jar").is_file());
        assert_eq!(read_binding(&clone).name, "clone");
        // The original is untouched.
        assert!(dir.join("saves/world.dat").is_file());
        assert_eq!(list_for(&store, "26.3").len(), 2);
    }

    #[test]
    fn moving_an_instance_between_versions_carries_its_data() {
        let (store, _) = scratch("move");
        let dir = create(&store, "1.20.4", "SMP").unwrap();
        std::fs::write(dir.join("saves/level.dat"), "world").unwrap();
        let moved = set_version(&store, "1.20.4", "SMP", "26.3").unwrap();
        assert_eq!(moved, store.instance("26.3", "SMP"));
        assert!(moved.join("saves/level.dat").is_file());
        assert_eq!(read_binding(&moved).version, "26.3");
        assert!(list_for(&store, "1.20.4").is_empty());
        assert_eq!(list_for(&store, "26.3").len(), 1);
        assert!(set_version(&store, "26.3", "SMP", "").is_err());
    }

    #[test]
    fn remove_refuses_to_reach_outside_its_root() {
        let (store, _) = scratch("remove");
        std::fs::create_dir_all(store.instances().join("keepme")).unwrap();
        std::fs::write(store.instances().join("keepme").join("options.txt"), "x").unwrap();
        assert!(remove(&store, "26.3", "../keepme").is_err());
        assert!(store.instances().join("keepme").exists());
        let dir = create(&store, "26.3", "doomed").unwrap();
        remove(&store, "26.3", "doomed").unwrap();
        assert!(!dir.exists());
        assert!(remove(&store, "26.3", "doomed").is_err());
    }

    #[test]
    fn an_instance_moved_by_hand_still_reports_its_bucket_version() {
        // No binding file at all: the migration brings folders in like this, and
        // the list must not show them as version-less.
        let (store, _) = scratch("legacy");
        let dir = store.instance("26.3", "veteran");
        std::fs::create_dir_all(dir.join("saves")).unwrap();
        std::fs::write(dir.join("options.txt"), "x").unwrap();
        let rows = list_for(&store, "26.3");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].version, "26.3");
        assert_eq!(rows[0].name, "veteran");
    }

    #[test]
    fn a_bucket_is_not_mistaken_for_an_instance() {
        let (store, _) = scratch("bucket");
        create(&store, "26.3", "one").unwrap();
        create(&store, "1.21.1", "two").unwrap();
        // Walking the whole tree finds the two instances, never the buckets.
        let all = list_all(&store);
        assert_eq!(all.len(), 2);
        assert!(
            all.iter().all(|i| i.name != "26.3" && i.name != "1.21.1"),
            "{:?}",
            all.iter().map(|i| i.name.clone()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn archive_preserves_play_data_and_records_restore_location() {
        let (store, root) = scratch("archive");
        let source = create(&store, "1.21.1", "My SMP").unwrap();
        std::fs::create_dir_all(source.join("saves/world")).unwrap();
        std::fs::write(source.join("saves/world/level.dat"), "keep-world").unwrap();
        let old_profile = std::fs::read(source.join(crate::config::Config::PROFILE)).unwrap();
        let archived = archive(&store, "1.21.1", "My SMP").unwrap();
        assert!(!source.exists());
        assert!(archived.starts_with(root.join("deleted-profiles")));
        assert_eq!(
            std::fs::read_to_string(archived.join("saves/world/level.dat")).unwrap(),
            "keep-world"
        );
        assert_eq!(
            std::fs::read(archived.join(crate::config::Config::PROFILE)).unwrap(),
            old_profile
        );
        let manifest =
            crate::store::read_json(&archived.parent().unwrap().join("manifest.json")).unwrap();
        assert_eq!(manifest["originalPath"], serde_json::json!(source));
        assert_eq!(manifest["name"], "My SMP");
        assert_eq!(manifest["version"], "1.21.1");
        assert!(list_all(&store).is_empty());
        create(&store, "1.21.1", "My SMP").unwrap();
        let second = archive(&store, "1.21.1", "My_SMP").unwrap();
        assert_ne!(archived, second);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn archival_failure_leaves_source_untouched() {
        let (store, root) = scratch("archive-failure");
        let source = create(&store, "1.21.1", "safe").unwrap();
        std::fs::write(source.join("options.txt"), "do-not-touch").unwrap();
        std::fs::write(root.join("deleted-profiles"), "not-a-folder").unwrap();
        assert!(archive(&store, "1.21.1", "safe").is_err());
        assert_eq!(
            std::fs::read_to_string(source.join("options.txt")).unwrap(),
            "do-not-touch"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn every_operation_rejects_unsafe_source_names_and_versions() {
        let (store, root) = scratch("all-validation");
        let source = create(&store, "1.21.1", "safe").unwrap();
        for bad in [
            "",
            "../escape",
            "nested/name",
            "nested\\name",
            ".hidden",
            "NUL",
            "COM1.txt",
            "trailing.",
        ] {
            assert!(create(&store, bad, "new").is_err());
            assert!(rename(&store, bad, "safe", "new").is_err());
            assert!(copy(&store, bad, "safe", "new").is_err());
            assert!(remove(&store, bad, "safe").is_err());
            assert!(set_version(&store, bad, "safe", "1.20.4").is_err());
            assert!(set_version(&store, "1.21.1", "safe", bad).is_err());
            assert!(rename(&store, "1.21.1", bad, "new").is_err());
            assert!(copy(&store, "1.21.1", bad, "new").is_err());
            assert!(remove(&store, "1.21.1", bad).is_err());
            assert!(source.is_dir());
        }
        let unknown = store.instance("1.21.1", "unknown");
        std::fs::create_dir(&unknown).unwrap();
        std::fs::write(unknown.join("unrelated.txt"), "keep").unwrap();
        assert!(archive(&store, "1.21.1", "unknown").is_err());
        assert!(unknown.is_dir());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sanitized_and_case_collisions_never_overwrite_a_profile() {
        let (store, root) = scratch("collisions");
        let source = create(&store, "1.21.1", "My SMP").unwrap();
        assert!(create(&store, "1.21.1", "My_SMP").is_err());
        assert!(create(&store, "1.21.1", "my_smp").is_err());
        assert!(copy(&store, "1.21.1", "My SMP", "My_SMP").is_err());
        assert!(rename(&store, "1.21.1", "My SMP", "My_SMP").is_err());
        assert!(set_version(&store, "1.21.1", "My SMP", "1.21.1").is_err());
        assert_eq!(read_binding(&source).name, "My SMP");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn copy_preserves_independent_content_and_sparse_identity() {
        let (store, root) = scratch("copy-isolation");
        let source = create(&store, "1.21.1", "source").unwrap();
        for (folder, file) in [
            ("mods", "a.jar"),
            ("saves/world", "level.dat"),
            ("shaderpacks", "a.zip"),
            ("config", "mod.cfg"),
            ("logs", "huge.log"),
            ("natives", "cache.bin"),
        ] {
            std::fs::create_dir_all(source.join(folder)).unwrap();
            std::fs::write(source.join(folder).join(file), "original").unwrap();
        }
        crate::config::write_json_atomic(
            &source.join(crate::config::Config::PROFILE),
            &serde_json::json!({
                "version":"wrong", "instance":"stale", "memoryMb":6144, "future":{"keep":true}
            }),
        )
        .unwrap();
        let cloned = copy(&store, "1.21.1", "source", "clone").unwrap();
        for file in [
            "mods/a.jar",
            "saves/world/level.dat",
            "shaderpacks/a.zip",
            "config/mod.cfg",
        ] {
            assert_eq!(
                std::fs::read_to_string(cloned.join(file)).unwrap(),
                "original"
            );
        }
        assert!(!cloned.join("logs").exists());
        assert!(!cloned.join("natives").exists());
        std::fs::write(cloned.join("mods/a.jar"), "changed").unwrap();
        assert_eq!(
            std::fs::read_to_string(source.join("mods/a.jar")).unwrap(),
            "original"
        );
        let patch = crate::store::read_json(&cloned.join(crate::config::Config::PROFILE)).unwrap();
        assert_eq!(patch["instance"], serde_json::json!(cloned));
        assert_eq!(patch["version"], "1.21.1");
        assert_eq!(patch["memoryMb"], 6144);
        assert_eq!(patch["future"]["keep"], true);
        assert!(patch.get("username").is_none());
        let moved = rename(&store, "1.21.1", "clone", "renamed").unwrap();
        assert_eq!(
            crate::store::read_json(&moved.join(crate::config::Config::PROFILE)).unwrap()["instance"],
            serde_json::json!(moved)
        );
        let rebound = set_version(&store, "1.21.1", "renamed", "1.20.4").unwrap();
        let patch = crate::store::read_json(&rebound.join(crate::config::Config::PROFILE)).unwrap();
        assert_eq!(patch["instance"], serde_json::json!(rebound));
        assert_eq!(patch["version"], "1.20.4");
        assert_eq!(patch["memoryMb"], 6144);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn malformed_profile_prevents_move_and_copy_without_touching_source() {
        let (store, root) = scratch("invalid-profile");
        let source = create(&store, "1.21.1", "source").unwrap();
        std::fs::write(source.join(crate::config::Config::PROFILE), "broken json").unwrap();
        assert!(rename(&store, "1.21.1", "source", "renamed").is_err());
        assert!(set_version(&store, "1.21.1", "source", "1.20.4").is_err());
        assert!(copy(&store, "1.21.1", "source", "clone").is_err());
        assert!(source.is_dir());
        assert!(!store.instance("1.21.1", "renamed").exists());
        assert!(!store.instance("1.21.1", "clone").exists());
        assert_eq!(
            std::fs::read_to_string(source.join(crate::config::Config::PROFILE)).unwrap(),
            "broken json"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn discovery_is_shallow_and_keeps_flat_legacy_profiles() {
        let (store, root) = scratch("shallow");
        let profile = create(&store, "1.21.1", "normal").unwrap();
        std::fs::create_dir_all(profile.join("saves/world/region/deeper")).unwrap();
        let large =
            std::fs::File::create(profile.join("saves/world/region/deeper/r.0.0.mca")).unwrap();
        large.set_len(5 * 1_048_576).unwrap();
        drop(large);
        let flat = store.instances().join("legacy");
        std::fs::create_dir(&flat).unwrap();
        crate::config::write_json_atomic(
            &flat.join(crate::config::Config::PROFILE),
            &serde_json::json!({"version":"1.20.4"}),
        )
        .unwrap();
        let too_deep = store.instances().join("misc/deep/hidden");
        std::fs::create_dir_all(&too_deep).unwrap();
        std::fs::write(too_deep.join("options.txt"), "not-a-profile-at-this-depth").unwrap();
        std::fs::create_dir_all(store.instances().join("empty-bucket")).unwrap();
        let rows = list_all(&store);
        assert_eq!(rows.len(), 2);
        let normal = rows.iter().find(|row| row.path == profile).unwrap();
        assert_eq!(normal.worlds(), 1);
        assert_eq!(normal.size_mb, 0);
        assert_eq!(normal.last_played, None);
        assert_eq!(list_for(&store, "1.20.4")[0].path, flat);
        let archived = archive(&store, "1.20.4", "legacy").unwrap();
        assert!(archived.join(crate::config::Config::PROFILE).is_file());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn links_cannot_escape_discovery_copy_or_archival_boundaries() {
        use std::os::unix::fs::symlink;
        let (store, root) = scratch("links");
        let external = root.join("external");
        std::fs::create_dir(&external).unwrap();
        std::fs::write(external.join("options.txt"), "outside").unwrap();
        let source = create(&store, "1.21.1", "source").unwrap();
        symlink(&external, store.instance("1.21.1", "linked")).unwrap();
        assert!(archive(&store, "1.21.1", "linked").is_err());
        assert!(create(&store, "1.21.1", "linked").is_err());
        symlink(&source, source.join("saves/loop")).unwrap();
        assert!(copy(&store, "1.21.1", "source", "clone").is_err());
        assert!(!store.instance("1.21.1", "clone").exists());
        assert_eq!(list_all(&store).len(), 1);
        assert_eq!(
            std::fs::read_to_string(external.join("options.txt")).unwrap(),
            "outside"
        );
        std::fs::remove_file(source.join("saves/loop")).unwrap();
        std::fs::remove_file(store.instance("1.21.1", "linked")).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn age_label_reads_like_a_person() {
        assert_eq!(age_label(None), "never");
        assert_eq!(age_label(Some(SystemTime::now())), "just now");
    }
}

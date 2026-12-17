//! Saturn's native add-ons on the launcher side.
//!
//! The client keeps several option files beside `options.txt`. The launcher
//! owns one contract — `saturn-addons.json`, shared with the engine through
//! `crate::addon_config` — and mirrors it into the buses the client actually
//! reads today:
//!
//! * `saturn-extras.txt`  — fullbright, zoom, FPS/keystrokes, minimap, mouse tweaks
//! * `saturn-mods.txt`    — the bundled Saturn UI content packs (on by default)
//! * `options.txt`       — `resourcePacks` list
//! * `saturn-graphics.txt`— `pickedShaderPack`, changed only by its own toggle
//!
//! Every writer preserves lines it does not own, so in-game edits and options
//! from a future client survive a launcher save.

use crate::addon_config::{AddonConfig, CrosshairStyle, InputDisplay, ReachMode, SprintMode};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use zip::ZipArchive;

/// The six baked UI packs, embedded so an installed launcher never depends on
/// the source tree. `design/theme-mod/tools/bake.mjs` is their kiln.
const THEME_ARCHIVE: &[u8] = include_bytes!("../assets/saturn-packs.zip");

pub const CONFIG_FILE: &str = crate::addon_config::FILE;
pub const OPTIONS_FILE: &str = "options.txt";
pub const EXTRAS_FILE: &str = "saturn-extras.txt";
pub const GRAPHICS_FILE: &str = "saturn-graphics.txt";
pub const MODS_FILE: &str = "saturn-mods.txt";
pub const RESOURCE_DIR: &str = "resourcepacks";
pub const SHADER_DIR: &str = "shaderpacks";
pub const MODS_DIR: &str = "saturn-mods";
/// Hash of the bundled UI packs, kept in the profile so a launcher update can
/// refresh its own sprites without touching anything the player added.
pub const STAMP_FILE: &str = "saturn-packs.stamp";

/// The six bundled content packs that wear the launcher's skin in-game.
pub const THEME_IDS: &[&str] = &[
    "saturn_theme",
    "saturn_theme_title",
    "saturn_theme_hud",
    "saturn_theme_inventory",
    "saturn_theme_chat",
    "saturn_theme_credits",
];

pub const SATURN_CLIENT_ID: &str = "saturn_client";
pub const METEOR_ID: &str = SATURN_CLIENT_ID;

/// True when the Saturn Client native mod is installed in this profile.
pub fn saturn_client_installed(dir: &Path) -> bool {
    dir.join(MODS_DIR).join(SATURN_CLIENT_ID).join("saturn-mod.toml").is_file()
}

pub fn meteor_installed(dir: &Path) -> bool {
    saturn_client_installed(dir)
}

/// Ensure Saturn Client mod is installed in the profile's saturn-mods folder.
pub fn ensure_saturn_client_mod(dir: &Path) -> Result<(), String> {
    if saturn_client_installed(dir) {
        return Ok(());
    }
    let target = dir.join(MODS_DIR).join(SATURN_CLIENT_ID);
    crate::addon_config::reject_links(&target)?;
    fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    let toml = r#"id = "saturn_client"
name = "Saturn Client"
version = "1.0.0"
description = "Built-in native utility client with an in-game GUI, combat, movement, render, and world enhancement modules. Press Right Shift in game to open."
authors = ["Saturn Team"]
api = "0.2"
side = "client"
capabilities = ["registries", "gui"]
"#;
    atomic_write(&target.join("saturn-mod.toml"), toml.as_bytes())
}

pub fn ensure_meteor_mod(dir: &Path) -> Result<(), String> {
    ensure_saturn_client_mod(dir)
}

/// Optional overlays: the source tree while developing, or a `saturn-packs`
/// folder beside an installed launcher. The embedded cartridge is the base.
fn bundled_packs() -> Vec<PathBuf> {
    let mut roots = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../design/theme-mod/packs")];
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.to_path_buf()))
    {
        roots.push(dir.join("saturn-packs"));
    }
    roots
}

/// Load the profile's contract. A broken file is reported, never replaced.
pub fn load(dir: &Path) -> Result<AddonConfig, String> {
    AddonConfig::load(dir)
}

/// Install Saturn's default-on native UI packs before a native launch.
/// An existing contract is never overwritten, including one that turns the
/// theme off, but the bundled sprites are refreshed when this launcher ships a
/// newer cartridge. A profile created by an older build keeps its old broken
/// inventory/tab textures forever otherwise.
pub fn ensure_defaults(dir: &Path) -> Result<(), String> {
    let _ = ensure_saturn_client_mod(dir);
    if !dir.join(CONFIG_FILE).exists() {
        return save(dir, &AddonConfig::default());
    }
    let cfg = AddonConfig::load(dir).unwrap_or_default();
    if cfg.ui_theme {
        install_theme(dir)?;
    }
    Ok(())
}

/// Persist the contract and mirror it into every bus the client reads.
pub fn save(dir: &Path, cfg: &AddonConfig) -> Result<(), String> {
    let mut cfg = cfg.clone();
    cfg.normalize();
    cfg.save(dir)?;
    sync_legacy(dir, &cfg)
}

/// Push the contract's live fields into the client's existing option files.
/// Failures are collected so one bad file does not hide the others.
pub fn sync_legacy(dir: &Path, cfg: &AddonConfig) -> Result<(), String> {
    let mut errors = Vec::new();
    // Shader selection is owned by its own toggle; a save must not erase it.
    for result in [
        write_pairs(&dir.join(EXTRAS_FILE), &extras_pairs(cfg)),
        set_theme_enabled(dir, cfg.ui_theme),
    ] {
        if let Err(error) = result {
            errors.push(error);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// The `saturn-extras.txt` keys this launcher owns, derived from the contract.
fn extras_pairs(cfg: &AddonConfig) -> Vec<(String, String)> {
    let flag = |on: bool| if on { "true" } else { "false" }.to_string();
    let hud = &cfg.hud;
    let keys_only = matches!(hud.input_display, InputDisplay::Keyboard);
    let mouse_only = matches!(hud.input_display, InputDisplay::Mouse);
    let map = &cfg.minimap;
    let corner = |p: &crate::addon_config::Position| {
        let left = p.x <= 0.5;
        let top = p.y <= 0.5;
        match (top, left) {
            (true, true) => "top_left",
            (true, false) => "top_right",
            (false, true) => "bottom_left",
            (false, false) => "bottom_right",
        }
        .to_string()
    };
    let zoom_level = cfg.zoom_factor.round().clamp(2.0, 10.0) as u8;
    let size = [64u16, 96, 128]
        .into_iter()
        .min_by_key(|s| (*s as i32 - map.size as i32).abs())
        .unwrap_or(96);
    let zoom = [0.5f32, 1.0, 2.0, 4.0]
        .into_iter()
        .min_by(|a, b| {
            (a - map.blocks_per_pixel)
                .abs()
                .partial_cmp(&(b - map.blocks_per_pixel).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(1.0);
    let rgba = |color: [u8; 4]| format!("{},{},{},{}", color[0], color[1], color[2], color[3]);
    let sprint = match cfg.sprint {
        SprintMode::Hold => "hold",
        SprintMode::Toggle => "toggle",
        SprintMode::Always => "always",
    };
    let reach = match cfg.reach.mode {
        ReachMode::Crosshair => "crosshair",
        ReachMode::Nearby => "nearby",
    };
    let crosshair = match cfg.crosshair.style {
        CrosshairStyle::Vanilla => "vanilla",
        CrosshairStyle::Cross => "cross",
        CrosshairStyle::Dot => "dot",
        CrosshairStyle::Ring => "ring",
        CrosshairStyle::Image => "image",
    };
    let waypoints = serde_json::to_string(&cfg.waypoints).unwrap_or_else(|_| "[]".into());
    vec![
        ("fullbright".into(), flag(cfg.fullbright)),
        ("xray".into(), flag(cfg.xray)),
        ("freecam".into(), flag(cfg.freecam)),
        ("freecamSpeed".into(), cfg.freecam_speed.to_string()),
        ("motionBlur".into(), cfg.motion_blur.to_string()),
        ("itemPhysics".into(), flag(cfg.item_physics)),
        ("shulkerPreview".into(), flag(cfg.shulker_preview)),
        ("shortFire".into(), flag(cfg.short_fire)),
        ("shortShield".into(), flag(cfg.short_shield)),
        ("sprintMode".into(), sprint.into()),
        ("uiTheme".into(), flag(cfg.ui_theme)),
        ("uiMotion".into(), flag(cfg.ui_motion)),
        ("uiOpacity".into(), cfg.ui_opacity.to_string()),
        ("zoom".into(), flag(cfg.zoom)),
        ("zoomKey".into(), cfg.zoom_key.clone()),
        ("zoomLevel".into(), zoom_level.to_string()),
        ("zoomSmooth".into(), flag(cfg.zoom_smooth)),
        ("zoomSensitivity".into(), flag(cfg.zoom_scroll)),
        ("fps".into(), flag(hud.fps)),
        ("fpsCorner".into(), corner(&hud.stats_position)),
        ("keystrokes".into(), flag(hud.keystrokes && !mouse_only)),
        ("keystrokesCorner".into(), corner(&hud.keys_position)),
        ("keystrokesCps".into(), flag(hud.cps && !keys_only)),
        ("hudCoordinates".into(), flag(hud.coordinates)),
        ("hudPing".into(), flag(hud.ping)),
        ("hudArmor".into(), flag(hud.armor)),
        ("hudEffects".into(), flag(hud.effects)),
        ("hudTotems".into(), flag(hud.totems)),
        ("hudScale".into(), hud.scale.to_string()),
        ("hudOpacity".into(), hud.opacity.to_string()),
        ("minimap".into(), flag(map.enabled)),
        ("minimapCorner".into(), corner(&map.position)),
        ("minimapSize".into(), size.to_string()),
        ("minimapShape".into(), if map.round { "round" } else { "square" }.into()),
        ("minimapZoom".into(), zoom.to_string()),
        ("minimapRotate".into(), flag(map.rotate)),
        ("reachDisplay".into(), flag(cfg.reach.enabled)),
        ("reachMode".into(), reach.into()),
        ("hitboxFar".into(), rgba(cfg.hitbox_far)),
        ("hitboxReach".into(), rgba(cfg.hitbox_reach)),
        ("crosshairStyle".into(), crosshair.into()),
        ("crosshairSize".into(), cfg.crosshair.size.to_string()),
        ("crosshairGap".into(), cfg.crosshair.gap.to_string()),
        ("crosshairThickness".into(), cfg.crosshair.thickness.to_string()),
        ("crosshairColor".into(), rgba(cfg.crosshair.color)),
        ("crosshairOutline".into(), flag(cfg.crosshair.outline)),
        ("crosshairImage".into(), cfg.crosshair.image.clone()),
        ("enhancedChat".into(), flag(cfg.chat.enhanced)),
        ("chatTimestamps".into(), flag(cfg.chat.timestamps)),
        ("autoGg".into(), flag(cfg.chat.auto_gg)),
        ("ggMessage".into(), cfg.chat.gg_message.clone()),
        ("killSound".into(), flag(cfg.kill_sound.enabled)),
        ("killSoundEvent".into(), cfg.kill_sound.event.clone()),
        ("killSoundFile".into(), cfg.kill_sound.file.clone()),
        ("killSoundVolume".into(), cfg.kill_sound.volume.to_string()),
        ("killSoundEffects".into(), flag(cfg.kill_sound.effects)),
        ("waypoints".into(), waypoints),
        ("foodInfo".into(), flag(cfg.food_info)),
        ("mouseTweaks".into(), flag(cfg.mouse_tweaks)),
        ("sort".into(), flag(cfg.sort)),
    ]
}

/// Replace or append `key:value` lines without touching anything else.
pub fn write_pairs(path: &Path, pairs: &[(String, String)]) -> Result<(), String> {
    if pairs.is_empty() {
        return Ok(());
    }
    crate::addon_config::reject_links(path)?;
    let owned: BTreeMap<&str, &str> = pairs
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let mut lines: Vec<String> = fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    for line in &mut lines {
        if let Some((key, _)) = line.split_once(':') {
            if let Some(value) = owned.get(key.trim()) {
                *line = format!("{}:{}", key.trim(), value);
            }
        }
    }
    let present: Vec<String> = lines
        .iter()
        .filter_map(|l| l.split_once(':').map(|(k, _)| k.trim().to_string()))
        .collect();
    for (key, value) in pairs {
        if !present.iter().any(|k| k == key) {
            lines.push(format!("{key}:{value}"));
        }
    }
    let mut text = lines.join("\n");
    text.push('\n');
    atomic_write(path, text.as_bytes())
}

/// A write that cannot leave a half-file behind if the process is killed.
fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let pending = path.with_extension(format!(
        "{}.{}.pending",
        path.extension().and_then(|e| e.to_str()).unwrap_or("txt"),
        std::process::id()
    ));
    let result = (|| -> std::io::Result<()> {
        fs::write(&pending, bytes)?;
        fs::rename(&pending, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&pending);
    }
    result.map_err(|e| format!("Cannot write {}: {e}", path.display()))
}

/// Read a single `key:value` line out of one of the client's option files.
fn read_value(path: &Path, key: &str) -> String {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            (k.trim() == key).then(|| v.trim().to_string())
        })
        .unwrap_or_default()
}

/// The `resourcePacks` list in `options.txt`, bottom first.
pub fn selected_resource_packs(dir: &Path) -> Vec<String> {
    let raw = read_value(&dir.join(OPTIONS_FILE), "resourcePacks");
    if raw.is_empty() {
        return Vec::new();
    }
    serde_json::from_str::<Vec<String>>(&raw).unwrap_or_default()
}

/// Add or remove one resource pack while keeping the rest of `options.txt`.
pub fn set_resource_pack(dir: &Path, id: &str, on: bool) -> Result<(), String> {
    let path = dir.join(OPTIONS_FILE);
    crate::addon_config::reject_links(&path)?;
    let mut selected = selected_resource_packs(dir);
    selected.retain(|p| p != id);
    if on {
        selected.push(id.to_string());
    }
    let list = serde_json::to_string(&selected).map_err(|e| e.to_string())?;
    let mut lines: Vec<String> = fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    let mut found = false;
    for line in &mut lines {
        if line.split_once(':').is_some_and(|(k, _)| k.trim() == "resourcePacks") {
            *line = format!("resourcePacks:{list}");
            found = true;
        }
    }
    if !found {
        lines.push(format!("resourcePacks:{list}"));
    }
    let mut text = lines.join("\n");
    text.push('\n');
    atomic_write(&path, text.as_bytes())
}

/// The shader pack the client has picked, empty for none.
pub fn selected_shader_pack(dir: &Path) -> String {
    read_value(&dir.join(GRAPHICS_FILE), "pickedShaderPack")
}

/// Pick a shader pack (or clear it with `None`) in `saturn-graphics.txt`.
pub fn set_shader_pack(dir: &Path, pack: Option<&str>) -> Result<(), String> {
    write_pairs(
        &dir.join(GRAPHICS_FILE),
        &[("pickedShaderPack".into(), pack.unwrap_or_default().into())],
    )
}

/// `saturn-mods.txt` lines for the bundled UI packs. Other mods keep their lines.
pub fn set_theme_enabled(dir: &Path, on: bool) -> Result<(), String> {
    if on {
        install_theme(dir)?;
    }
    let path = dir.join(MODS_FILE);
    crate::addon_config::reject_links(&path)?;
    let value = if on { "true" } else { "false" };
    let mut lines: Vec<String> = fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .filter(|line| {
            !THEME_IDS.iter().any(|id| {
                line.split_once(':')
                    .is_some_and(|(k, _)| k.trim() == format!("mod.{id}"))
            })
        })
        .collect();
    for id in THEME_IDS {
        lines.push(format!("mod.{id}:{value}"));
    }
    let mut text = lines.join("\n");
    text.push('\n');
    atomic_write(&path, text.as_bytes())
}

/// True when all six bundled UI packs are actually present in the profile.
pub fn theme_installed(dir: &Path) -> bool {
    THEME_IDS
        .iter()
        .all(|id| dir.join(MODS_DIR).join(id).join("saturn-mod.toml").is_file())
}

/// Copy the bundled UI packs into the profile. The embedded cartridge is the
/// base; a source-tree or installed overlay can refresh the sprites without a
/// rebuild. Symlinked sources and archive path escapes are refused.
///
/// A profile made by an older launcher already has all six packs, so the old
/// "installed means done" shortcut left its broken sprites in place forever.
/// The stamp is a hash of every bundled byte: an unchanged build is a no-op,
/// while a new cartridge re-extracts only the launcher-owned pack files.
pub fn install_theme(dir: &Path) -> Result<(), String> {
    let target = dir.join(MODS_DIR);
    crate::addon_config::reject_links(&target)?;
    let stamp = pack_stamp();
    let stamp_path = dir.join(STAMP_FILE);
    let current = fs::read_to_string(&stamp_path).unwrap_or_default();
    if theme_installed(dir) && current.trim() == stamp {
        return Ok(());
    }
    install_theme_archive(&target)?;
    if let Some(source) = bundled_packs().into_iter().find(|root| root.is_dir()) {
        for id in THEME_IDS {
            let from = source.join(id);
            if from.is_dir() && crate::addon_config::reject_links(&from).is_ok() {
                copy_tree(&from, &target.join(id))?;
            }
        }
    }
    prune_theme(&target)?;
    if !theme_installed(dir) {
        return Err("The bundled Saturn UI packs are incomplete.".into());
    }
    crate::addon_config::reject_links(&stamp_path)?;
    atomic_write(&stamp_path, stamp.as_bytes())?;
    Ok(())
}

/// Hash of the embedded cartridge plus any overlay, so a rebuilt launcher
/// refreshes the profile's UI sprites exactly once.
fn pack_stamp() -> String {
    let mut digest = Sha256::new();
    digest.update(THEME_ARCHIVE);
    if let Some(source) = bundled_packs().into_iter().find(|root| root.is_dir()) {
        for id in THEME_IDS {
            let mut paths = Vec::new();
            collect_files(&source.join(id), &mut paths);
            paths.sort();
            for path in paths {
                digest.update(path.to_string_lossy().as_bytes());
                if let Ok(bytes) = fs::read(&path) {
                    digest.update(bytes);
                }
            }
        }
    }
    format!("{:x}", digest.finalize())
}

/// Files under `root`, skipping links so a crafted overlay cannot read outside
/// the pack folder into the stamp.
fn collect_files(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if crate::addon_config::reject_links(&path).is_err() {
            continue;
        }
        if path.is_dir() {
            collect_files(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

/// Remove launcher-owned sprites a newer cartridge no longer ships.
/// Extraction only overwrites, so a renamed or dropped sprite would otherwise
/// linger in the profile and keep dressing the HUD forever — the same bug the
/// stamp fixed for changed bytes, for files that disappeared.
fn prune_theme(target: &Path) -> Result<(), String> {
    let mut keep = std::collections::BTreeSet::new();
    let mut archive = ZipArchive::new(Cursor::new(THEME_ARCHIVE))
        .map_err(|e| format!("Cannot read bundled Saturn UI packs: {e}"))?;
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index(index) else {
            continue;
        };
        let Some(relative) = safe_archive_path(entry.name()) else {
            continue;
        };
        let relative = relative.to_string_lossy().replace('\\', "/");
        if THEME_IDS
            .iter()
            .any(|id| relative.starts_with(&format!("{id}/")))
        {
            keep.insert(relative);
        }
    }
    if let Some(source) = bundled_packs().into_iter().find(|root| root.is_dir()) {
        for id in THEME_IDS {
            let mut paths = Vec::new();
            collect_files(&source.join(id), &mut paths);
            for path in paths {
                if let Ok(relative) = path.strip_prefix(&source) {
                    keep.insert(relative.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    for id in THEME_IDS {
        let mut files = Vec::new();
        collect_files(&target.join(id), &mut files);
        for path in files {
            let Ok(relative) = path.strip_prefix(target) else {
                continue;
            };
            let relative = relative.to_string_lossy().replace('\\', "/");
            if !keep.contains(&relative) {
                fs::remove_file(&path)
                    .map_err(|e| format!("Cannot remove {}: {e}", path.display()))?;
            }
        }
    }
    Ok(())
}

/// Extract the embedded packs with a strict path and size budget.
fn install_theme_archive(target: &Path) -> Result<(), String> {
    fs::create_dir_all(target).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(Cursor::new(THEME_ARCHIVE))
        .map_err(|e| format!("Cannot read bundled Saturn UI packs: {e}"))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| format!("Cannot read bundled Saturn UI pack: {e}"))?;
        if entry.size() > 1 << 20 {
            return Err("A bundled Saturn UI sprite exceeds 1 MiB.".into());
        }
        let Some(relative) = safe_archive_path(entry.name()) else {
            continue;
        };
        if entry.unix_mode().is_some_and(|mode| mode & 0o170000 == 0o120000) {
            continue;
        }
        let out = target.join(relative);
        if !out.starts_with(target) {
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut file = fs::File::create(&out)
            .map_err(|e| format!("Cannot write {}: {e}", out.display()))?;
        std::io::copy(&mut entry, &mut file)
            .map_err(|e| format!("Cannot write {}: {e}", out.display()))?;
    }
    Ok(())
}

fn safe_archive_path(name: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in name.replace('\\', "/").split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains(':') {
            continue;
        }
        out.push(part);
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| e.to_string())?;
    let entries = fs::read_dir(from).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let dest = to.join(name);
        if crate::addon_config::reject_links(&path).is_err() {
            continue;
        }
        if path.is_dir() {
            copy_tree(&path, &dest)?;
        } else if path.is_file() {
            fs::copy(&path, &dest).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackKind {
    Resource,
    Shader,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackEntry {
    /// `file/<name>` for resource packs, the file name for shader packs.
    pub id: String,
    pub title: String,
    pub path: PathBuf,
    pub kind: PackKind,
}

/// Packs the client would list on its own pack screens.
pub fn discover_packs(dir: &Path, kind: PackKind) -> Vec<PackEntry> {
    let (folder, id_prefix) = match kind {
        PackKind::Resource => (RESOURCE_DIR, "file/"),
        PackKind::Shader => (SHADER_DIR, ""),
    };
    let root = dir.join(folder);
    let Ok(entries) = fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut out: Vec<PackEntry> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || crate::addon_config::reject_links(&path).is_err() {
                return None;
            }
            let usable = match kind {
                PackKind::Resource => {
                    path.is_dir() || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))
                }
                PackKind::Shader => {
                    path.is_dir() && (path.join("shaders").is_dir() || path.join("saturn-shaders.toml").is_file())
                        || path.extension().is_some_and(|e| {
                            e.eq_ignore_ascii_case("zip") || e.eq_ignore_ascii_case("hshader")
                        })
                }
            };
            usable.then(|| PackEntry {
                id: format!("{id_prefix}{name}"),
                title: name,
                path,
                kind,
            })
        })
        .collect();
    out.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("saturn-addons-{}-{name}", std::process::id()))
    }

    #[test]
    fn saving_keeps_foreign_lines_and_mirrors_the_contract() {
        let dir = temp("sync");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(EXTRAS_FILE), "fullbright:false\nvendorFlag:7\n").unwrap();
        fs::write(dir.join(OPTIONS_FILE), "fov:0.5\nresourcePacks:[\"vanilla\"]\n").unwrap();
        let cfg = AddonConfig {
            fullbright: true,
            ui_theme: false,
            ..Default::default()
        };
        save(&dir, &cfg).unwrap();
        let extras = fs::read_to_string(dir.join(EXTRAS_FILE)).unwrap();
        assert!(extras.contains("fullbright:true"));
        assert!(extras.contains("vendorFlag:7"));
        assert!(fs::read_to_string(dir.join(OPTIONS_FILE)).unwrap().contains("fov:0.5"));
        assert!(AddonConfig::load(&dir).unwrap().fullbright);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hud_positions_scale_and_opacity_round_trip() {
        let dir = temp("hud");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut cfg = AddonConfig::default();
        cfg.hud.fps = true;
        cfg.hud.scale = 1.5;
        cfg.hud.opacity = 0.8;
        cfg.hud.stats_position = crate::addon_config::Position { x: 0.42, y: 0.13 };
        cfg.hud.armor_position = crate::addon_config::Position { x: 0.7, y: 0.8 };
        cfg.minimap.enabled = true;
        cfg.minimap.size = 120;
        save(&dir, &cfg).unwrap();
        let back = AddonConfig::load(&dir).unwrap();
        assert!(back.hud.fps);
        assert_eq!(back.hud.scale, 1.5);
        assert_eq!(back.hud.opacity, 0.8);
        assert_eq!(back.hud.stats_position, cfg.hud.stats_position);
        assert_eq!(back.hud.armor_position, cfg.hud.armor_position);
        assert_eq!(back.minimap.size, 120);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resource_pack_toggle_preserves_other_packs() {
        let dir = temp("packs");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(OPTIONS_FILE), "resourcePacks:[\"vanilla\"]\nlang:fr_fr\n").unwrap();
        set_resource_pack(&dir, "file/Saturn UI", true).unwrap();
        assert_eq!(selected_resource_packs(&dir), ["vanilla", "file/Saturn UI"]);
        set_resource_pack(&dir, "vanilla", false).unwrap();
        assert_eq!(selected_resource_packs(&dir), ["file/Saturn UI"]);
        assert!(fs::read_to_string(dir.join(OPTIONS_FILE)).unwrap().contains("lang:fr_fr"));
        set_shader_pack(&dir, Some("Golden Hour")).unwrap();
        assert_eq!(selected_shader_pack(&dir), "Golden Hour");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn defaults_never_overwrite_a_contract_or_shader_choice() {
        let dir = temp("defaults");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cfg = AddonConfig {
            fullbright: true,
            ui_theme: false,
            ..Default::default()
        };
        save(&dir, &cfg).unwrap();
        set_shader_pack(&dir, Some("Golden Hour")).unwrap();
        ensure_defaults(&dir).unwrap();
        let loaded = load(&dir).unwrap();
        assert!(loaded.fullbright);
        assert!(!loaded.ui_theme);
        assert_eq!(selected_shader_pack(&dir), "Golden Hour");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn embedded_theme_archive_installs_every_pack() {
        let dir = temp("archive");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        install_theme(&dir).unwrap();
        assert!(theme_installed(&dir));
        for id in THEME_IDS {
            assert!(dir.join(MODS_DIR).join(id).join("assets").is_dir());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_cartridge_drops_sprites_it_no_longer_ships() {
        let dir = temp("prune");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        install_theme(&dir).unwrap();
        let stale = dir.join(MODS_DIR).join(
            "saturn_theme_hud/assets/saturn_theme_hud/textures/gui/sprites/hud/removed.png",
        );
        fs::write(&stale, b"stale").unwrap();
        fs::remove_file(dir.join(STAMP_FILE)).unwrap();
        install_theme(&dir).unwrap();
        assert!(!stale.exists(), "a dropped sprite must not linger in the profile");
        assert!(theme_installed(&dir));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_cartridge_refreshes_stale_theme_sprites() {
        let dir = temp("stamp");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cfg = AddonConfig {
            ui_theme: true,
            ..Default::default()
        };
        save(&dir, &cfg).unwrap();
        assert!(theme_installed(&dir));
        let rel = "assets/saturn_theme_inventory/textures/gui/container/inventory.png";
        let sprite = dir.join(MODS_DIR).join("saturn_theme_inventory").join(rel);
        let expected = {
            let root = bundled_packs().into_iter().find(|r| r.is_dir()).unwrap();
            fs::read(root.join("saturn_theme_inventory").join(rel)).unwrap()
        };
        assert_eq!(fs::read(&sprite).unwrap(), expected);
        // A profile made by an older launcher has every pack but no stamp, and
        // its broken inventory sheet never got the new bake.
        fs::write(&sprite, b"stale").unwrap();
        fs::remove_file(dir.join(STAMP_FILE)).unwrap();
        ensure_defaults(&dir).unwrap();
        assert_eq!(fs::read(&sprite).unwrap(), expected);
        assert_eq!(
            fs::read_to_string(dir.join(STAMP_FILE)).unwrap().trim(),
            pack_stamp()
        );
        // The same cartridge is a no-op: a player's own edit survives.
        fs::write(&sprite, b"player edit").unwrap();
        ensure_defaults(&dir).unwrap();
        assert_eq!(fs::read(&sprite).unwrap(), b"player edit");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn theme_switch_keeps_other_mod_lines() {
        let dir = temp("theme");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(MODS_FILE), "mod.my_pack:true\nkey.my_pack.open:key.keyboard.k\n").unwrap();
        set_theme_enabled(&dir, false).unwrap();
        let text = fs::read_to_string(dir.join(MODS_FILE)).unwrap();
        assert!(text.contains("mod.my_pack:true"));
        assert!(text.contains("key.my_pack.open:key.keyboard.k"));
        assert!(text.contains("mod.saturn_theme:false"));
        let _ = fs::remove_dir_all(&dir);
    }
}

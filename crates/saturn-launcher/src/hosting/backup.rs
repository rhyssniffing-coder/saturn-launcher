//! Deleting a world on purpose.
//!
//! Wiping is the one irreversible thing this launcher offers, so it always
//! writes a zip first and refuses to proceed if that zip failed. The two scopes
//! are the two things people actually mean: "start a new map, keep my mods and
//! config" and "forget this server existed".

use super::{ServerRecord, dir_of, process};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Worlds and the player data inside them. Config, mods and jars survive.
    Worlds,
    /// Everything except the backups folder.
    Everything,
}

impl Scope {
    pub fn label(self) -> &'static str {
        match self {
            Self::Worlds => "Worlds & player data",
            Self::Everything => "Everything",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Self::Worlds => "World folders and player data. Mods and config stay.",
            Self::Everything => "The whole server folder.",
        }
    }
}

/// Bytes on disk, so the UI can say what a backup will cost before it runs.
pub fn size_of(dir: &Path) -> u64 {
    fn walk(dir: &Path, total: &mut u64, depth: usize) {
        if depth > 12 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => walk(&path, total, depth + 1),
                Ok(_) => {
                    if let Ok(meta) = entry.metadata() {
                        *total += meta.len();
                    }
                }
                _ => {}
            }
        }
    }
    let mut total = 0;
    walk(dir, &mut total, 0);
    total
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Zip the parts a scope would delete. Returns the archive path.
pub fn backup(record: &ServerRecord, scope: Scope, progress: &mut dyn FnMut(String)) -> Result<PathBuf, String> {
    let dir = dir_of(&record.id);
    if !dir.is_dir() {
        return Err("this server has no folder to back up".into());
    }
    let backups = dir.join("backups");
    std::fs::create_dir_all(&backups)
        .map_err(|e| format!("could not create {}: {e}", backups.display()))?;
    let stamp = timestamp();
    let name = match scope {
        Scope::Worlds => format!("{stamp}-worlds.zip"),
        Scope::Everything => format!("{stamp}-full.zip"),
    };
    let archive = backups.join(&name);
    progress(format!("Writing {}", name));

    let file = std::fs::File::create(&archive)
        .map_err(|e| format!("could not create {}: {e}", archive.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);

    let roots: Vec<PathBuf> = match scope {
        Scope::Worlds => process::world_dirs(&dir),
        Scope::Everything => vec![dir.clone()],
    };
    let skip = backups.clone();
    for root in roots {
        if !root.exists() {
            continue;
        }
        let base = if root == dir { dir.clone() } else { dir.clone() };
        add_tree(&mut zip, &root, &base, &skip, options)?;
    }
    zip.finish().map_err(|e| format!("could not finish {}: {e}", archive.display()))?;
    progress(format!("Backed up to {}", archive.display()));
    Ok(archive)
}

fn add_tree(
    zip: &mut zip::ZipWriter<std::fs::File>,
    root: &Path,
    base: &Path,
    skip: &Path,
    options: zip::write::SimpleFileOptions,
) -> Result<(), String> {
    fn walk(
        zip: &mut zip::ZipWriter<std::fs::File>,
        dir: &Path,
        base: &Path,
        skip: &Path,
        options: zip::write::SimpleFileOptions,
        depth: usize,
    ) -> Result<(), String> {
        if depth > 16 {
            return Ok(());
        }
        let Ok(entries) = std::fs::read_dir(dir) else { return Ok(()) };
        for entry in entries.flatten() {
            let path = entry.path();
            if path == skip {
                continue;
            }
            let Ok(kind) = entry.file_type() else { continue };
            let relative = path
                .strip_prefix(base)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if kind.is_dir() {
                zip.add_directory(format!("{relative}/"), options)
                    .map_err(|e| format!("could not add {relative}: {e}"))?;
                walk(zip, &path, base, skip, options, depth + 1)?;
            } else if kind.is_file() {
                // Session locks are meaningless in an archive and can be held
                // open by the server while the backup runs.
                if relative.ends_with("session.lock") {
                    continue;
                }
                zip.start_file(relative.clone(), options)
                    .map_err(|e| format!("could not add {relative}: {e}"))?;
                let mut source = std::fs::File::open(&path)
                    .map_err(|e| format!("could not read {relative}: {e}"))?;
                std::io::copy(&mut source, zip)
                    .map_err(|e| format!("could not write {relative}: {e}"))?;
            }
        }
        Ok(())
    }
    walk(zip, root, base, skip, options, 0)
}

/// Delete what the scope covers. The caller must have stopped the server first;
/// deleting a live world is how a `.mca` file ends up half-written.
pub fn wipe(record: &ServerRecord, scope: Scope, progress: &mut dyn FnMut(String)) -> Result<(), String> {
    let dir = dir_of(&record.id);
    if !dir.is_dir() {
        return Err("this server has no folder".into());
    }
    match scope {
        Scope::Worlds => {
            let dirs = process::world_dirs(&dir);
            if dirs.is_empty() {
                return Err("no world folders were found".into());
            }
            for world in dirs {
                progress(format!("Removing {}", world.display()));
                remove_dir(&world)?;
            }
            // The level seed lives in the properties; a fresh map needs a fresh
            // seed or every player spawns in the same place again.
            let props_path = super::props::path_for(&dir);
            let mut props = super::props::Properties::load(&props_path);
            props.set("level-seed", "");
            props.save(&props_path)?;
            // Advancements and stats live outside the world in some versions.
            for stale in ["usercache.json", "usernamecache.json"] {
                let path = dir.join(stale);
                if path.is_file() {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        Scope::Everything => {
            let backups = dir.join("backups");
            progress("Removing the server folder".into());
            for entry in std::fs::read_dir(&dir)
                .map_err(|e| format!("could not read {}: {e}", dir.display()))?
                .flatten()
            {
                let path = entry.path();
                if path == backups {
                    continue;
                }
                if path.is_dir() {
                    remove_dir(&path)?;
                } else {
                    std::fs::remove_file(&path)
                        .map_err(|e| format!("could not remove {}: {e}", path.display()))?;
                }
            }
        }
    }
    Ok(())
}

fn remove_dir(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    // Read-only chunks are normal on Windows after a crash.
    clear_readonly(path);
    std::fs::remove_dir_all(path).map_err(|e| format!("could not remove {}: {e}", path.display()))
}

fn clear_readonly(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().map(|k| k.is_dir()).unwrap_or(false) {
            clear_readonly(&path);
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            let mut permissions = meta.permissions();
            if permissions.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                permissions.set_readonly(false);
                let _ = std::fs::set_permissions(&path, permissions);
            }
        }
    }
}

fn timestamp() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    // Local time without a date crate: shift by the machine's offset once.
    let offset = local_offset_secs();
    let shifted = now as i64 + offset;
    let days = shifted.div_euclid(86_400);
    let seconds = shifted.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        seconds / 3600,
        (seconds % 3600) / 60,
        seconds % 60
    )
}

fn local_offset_secs() -> i64 {
    #[cfg(windows)]
    {
        // `GetTimeZoneInformation` needs winapi; the registry is already there.
        if let Ok(output) = super::silent("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "[int]([System.TimeZoneInfo]::Local.GetUtcOffset([datetime]::UtcNow).TotalSeconds)",
            ])
            .output()
            && output.status.success()
            && let Ok(text) = String::from_utf8(output.stdout)
            && let Ok(value) = text.trim().parse::<i64>()
        {
            return value;
        }
    }
    0
}

/// Howard Hinnant's days-to-civil, which is the shortest correct conversion
/// that does not pull in a date library.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Every archive this server has, newest first.
pub fn archives(record: &ServerRecord) -> Vec<(PathBuf, u64)> {
    let dir = dir_of(&record.id).join("backups");
    let Ok(entries) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut out: Vec<(PathBuf, u64)> = entries
        .flatten()
        .map(|entry| {
            let path = entry.path();
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            (path, size)
        })
        .filter(|(path, _)| path.extension().is_some_and(|e| e == "zip"))
        .collect();
    out.sort_by(|a, b| b.0.file_name().cmp(&a.0.file_name()));
    out
}

/// Delete an archive file from disk.
pub fn delete_archive(path: &Path) -> Result<(), String> {
    if path.is_file() {
        std::fs::remove_file(path).map_err(|e| format!("could not remove backup: {e}"))?;
    }
    Ok(())
}

/// Safely restore an archive into the server directory.
/// Validates paths against Zip Slip (directory traversal) vulnerabilities.
pub fn restore(
    record: &ServerRecord,
    archive: &Path,
    progress: &mut dyn FnMut(String),
) -> Result<(), String> {
    let dir = dir_of(&record.id);
    if !archive.is_file() {
        return Err("The backup file does not exist.".into());
    }
    let file_name = archive
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "backup.zip".into());
    progress(format!("Reading {}", file_name));

    let file = std::fs::File::open(archive)
        .map_err(|e| format!("could not open {}: {e}", archive.display()))?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|e| format!("could not read archive: {e}"))?;

    let canonical_dest = dir
        .canonicalize()
        .unwrap_or_else(|_| dir.clone());

    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| format!("could not read archive entry {i}: {e}"))?;
        let enclosed_name = entry
            .enclosed_name()
            .ok_or_else(|| "Archive contains invalid or malicious file path".to_string())?;

        let dest_path = dir.join(enclosed_name);
        // Security check: ensure path is strictly within the server directory
        if let Ok(canon) = dest_path.canonicalize() {
            if !canon.starts_with(&canonical_dest) && canon != canonical_dest {
                return Err("Malicious archive: directory traversal detected".into());
            }
        }

        if entry.is_dir() || entry.name().ends_with('/') {
            std::fs::create_dir_all(&dest_path)
                .map_err(|e| format!("could not create {}: {e}", dest_path.display()))?;
        } else {
            if let Some(parent) = dest_path.parent() {
                if !parent.exists() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
                }
            }
            let mut outfile = std::fs::File::create(&dest_path)
                .map_err(|e| format!("could not extract {}: {e}", dest_path.display()))?;
            std::io::copy(&mut entry, &mut outfile)
                .map_err(|e| format!("could not write {}: {e}", dest_path.display()))?;
        }
    }
    progress(format!("Restored {}", file_name));
    Ok(())
}

pub fn write_note(path: &Path, text: &str) -> Result<(), String> {
    let mut file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    file.write_all(text.as_bytes()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates_land_on_known_days() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_000), (2022, 1, 8));
    }

    #[test]
    fn sizes_read_sensibly() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(2048), "2.0 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MB");
    }
}

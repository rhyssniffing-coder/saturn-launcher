//! Release check and self-update against GitHub. All network and disk work runs
//! on a caller-owned worker; a failed check stays silent so an offline launch is
//! never interrupted.
//!
//! Updates prefer a small bsdiff patch (`Saturn-patch-<version>-<arch>.bsdiff`)
//! against the running binary and fall back to the full executable when the
//! release ships no patch or the patch does not apply.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const REPO: &str = "rhyssniffing-coder/saturn-launcher";
const API_LATEST: &str = "https://api.github.com/repos";
const SITE: &str = "https://github.com";
/// No launcher build or patch is anywhere near this size; cap a hostile response.
const MAX_LAUNCHER_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Update {
    pub version: String,
    pub url: String,
    /// A few plain-language lines from the release notes, for the popup.
    pub notes: Vec<String>,
    pub asset: Option<Asset>,
    pub patch: Option<Asset>,
    pub checksums: Option<Asset>,
}

#[derive(Debug, Clone)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: Option<String>,
}

/// The version a build reports to the updater. Cargo's package version stays
/// three-part (semver); a follow-up release carries a fourth part here so
/// binaries on the previous version see it as newer.
pub const RELEASE_VERSION: &str = "1.0.0";

pub fn current_version() -> &'static str {
    RELEASE_VERSION
}

/// The release asset built for the running launcher, if this platform has one.
fn asset_name() -> Option<&'static str> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "Saturn-Launcher-x64.exe",
        ("windows", "aarch64") => "Saturn-Launcher-x64.exe",
        ("windows", "x86") => "Saturn-Launcher-x86.exe",
        _ => return None,
    })
}

fn patch_name() -> Option<String> {
    let arch = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "x64",
        ("windows", "aarch64") => "x64",
        ("windows", "x86") => "x86",
        _ => return None,
    };
    Some(format!(
        "Saturn-patch-{}-{arch}.bsdiff",
        current_version()
    ))
}

/// `Ok(None)` when this build is current or no release is visible (none
/// published yet, or the repository is private).
pub fn check_latest() -> Result<Option<Update>, String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent(format!("SaturnLauncher/{}", RELEASE_VERSION))
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let url = format!("{API_LATEST}/{REPO}/releases/latest");
    let response = client.get(url).send().map_err(|e| e.to_string())?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err(format!("The update server answered {}", response.status()));
    }
    let release: Value = response.json().map_err(|e| e.to_string())?;
    Ok(parse_release(&release))
}

fn parse_release(release: &Value) -> Option<Update> {
    let tag = release["tag_name"].as_str()?;
    if tag.is_empty() || !is_newer(tag, current_version()) {
        return None;
    }
    let fallback = format!("{SITE}/{REPO}/releases");
    let asset = find_asset(release, asset_name()?);
    let patch = patch_name().and_then(|name| find_asset(release, &name));
    let checksums = release["assets"].as_array().and_then(|assets| {
        assets.iter().find_map(|candidate| {
            let name = candidate["name"].as_str()?;
            name.to_ascii_lowercase()
                .ends_with("checksums.txt")
                .then(|| find_asset(release, name))?
        })
    });
    Some(Update {
        version: tag.trim_start_matches('v').to_string(),
        url: release["html_url"]
            .as_str()
            .filter(|url| trusted(url))
            .unwrap_or(&fallback)
            .to_string(),
        notes: changelog(release["body"].as_str().unwrap_or_default()),
        asset,
        patch,
        checksums,
    })
}

/// A short, plain-language changelog from a release body: the first few
/// bullet lines, markdown links reduced to their text. The full notes stay on
/// the release page; the popup only needs the shape of the update.
fn changelog(body: &str) -> Vec<String> {
    const MAX_LINES: usize = 5;
    const MAX_CHARS: usize = 130;
    let mut out = Vec::new();
    for line in body.lines() {
        let line = line.trim();
        let Some(item) = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .or_else(|| line.strip_prefix("• "))
        else {
            continue;
        };
        let plain = plain_markdown(item);
        if plain.is_empty() {
            continue;
        }
        let mut shortened: String = plain.chars().take(MAX_CHARS).collect();
        if plain.chars().count() > MAX_CHARS {
            shortened.push('…');
        }
        out.push(shortened);
        if out.len() == MAX_LINES {
            break;
        }
    }
    out
}

fn plain_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '`' | '*' | '_' | '#' => {}
            '[' => {}
            ']' => {
                // Drop the link target that follows, `(https://…)`.
                if chars.peek() == Some(&'(') {
                    chars.next();
                    for c in chars.by_ref() {
                        if c == ')' {
                            break;
                        }
                    }
                }
            }
            ' ' => {
                if out.ends_with(' ') {
                    continue;
                }
                out.push(' ');
            }
            _ => out.push(c),
        }
    }
    out.trim().to_string()
}

/// Release hosts this updater is allowed to download from.
fn trusted(url: &str) -> bool {
    url.starts_with("https://github.com/") || url.starts_with("https://github.com/")
}

fn trusted_download(url: &str) -> bool {
    trusted(url)
        || url.starts_with("https://objects.githubusercontent.com/")
        || url.starts_with("https://release-assets.githubusercontent.com/")
}

fn find_asset(release: &Value, name: &str) -> Option<Asset> {
    release["assets"].as_array()?.iter().find_map(|asset| {
        if asset["name"].as_str() != Some(name) {
            return None;
        }
        let url = asset["browser_download_url"].as_str()?;
        if !trusted(url) {
            return None;
        }
        Some(Asset {
            name: name.to_string(),
            url: url.to_string(),
            size: asset["size"].as_u64().unwrap_or(0),
            sha256: asset["digest"]
                .as_str()
                .and_then(|digest| digest.strip_prefix("sha256:"))
                .map(str::to_string),
        })
    })
}

/// Download (or patch) the new launcher beside `exe`, verify it against the
/// release's published checksum, then swap it in place of `exe`. Windows allows
/// renaming a running executable, so the launcher keeps running from the old
/// file until the user restarts into the new one.
pub fn install(
    exe: &Path,
    update: &Update,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<PathBuf, String> {
    let full = update.asset.as_ref().ok_or(
        "This release has no build for your Windows version. Use the release page instead.",
    )?;
    let dir = exe
        .parent()
        .ok_or("The launcher path has no parent folder.")?;
    let name = file_name(exe)?;
    let staged = dir.join(format!("{name}.update"));
    // GitHub's API has no digest field; the release ships a checksums file.
    // An update without a published checksum is refused: installing an
    // unverified executable is worse than waiting for the next release.
    let expected = match full.sha256.clone() {
        Some(sha) => Some(sha),
        None => update
            .checksums
            .as_ref()
            .and_then(|asset| fetch_checksum(asset, &full.name).ok()),
    };
    let Some(expected) = expected else {
        let _ = std::fs::remove_file(&staged);
        return Err(
            "This release has no published checksum for your build; the update was refused."
                .into(),
        );
    };
    let mut from_patch = false;
    if let Some(patch) = update.patch.as_ref() {
        // A patch is only trusted when the result can be checked against the
        // full binary's published checksum.
        match apply_patch(patch, &expected, exe, &staged, on_progress) {
            Ok(()) => from_patch = true,
            Err(_) => {
                let _ = std::fs::remove_file(&staged);
            }
        }
    }
    if !from_patch {
        let downloaded = download(full, &staged, on_progress)?;
        if full.size > 0 && downloaded != full.size {
            let _ = std::fs::remove_file(&staged);
            return Err(format!(
                "The download stopped early ({downloaded} of {} bytes). Try again.",
                full.size
            ));
        }
        verify(&staged, full.size, Some(expected.as_str()))?;
    }
    let backup = dir.join(format!("{name}.old"));
    let _ = std::fs::remove_file(&backup);
    std::fs::rename(exe, &backup).map_err(|e| {
        let _ = std::fs::remove_file(&staged);
        format!("Could not replace the launcher (is its folder writable?): {e}")
    })?;
    if let Err(e) = std::fs::rename(&staged, exe) {
        let _ = std::fs::rename(&backup, exe);
        let _ = std::fs::remove_file(&staged);
        return Err(format!("Could not place the new launcher: {e}"));
    }
    Ok(exe.to_path_buf())
}

fn apply_patch(
    patch: &Asset,
    expected_sha256: &str,
    old_exe: &Path,
    staged: &Path,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    let patch_path = staged.with_extension("bsdiff");
    let downloaded = download(patch, &patch_path, on_progress)?;
    if patch.size > 0 && downloaded != patch.size {
        let _ = std::fs::remove_file(&patch_path);
        return Err("The update patch is incomplete.".into());
    }
    let result = (|| {
        let old = std::fs::read(old_exe).map_err(|e| e.to_string())?;
        let file = File::open(&patch_path).map_err(|e| e.to_string())?;
        let mut reader = flate2::read::GzDecoder::new(BufReader::new(file));
        let mut staged_bytes = Vec::new();
        bsdiff::patch(&old, &mut reader, &mut staged_bytes).map_err(|e| e.to_string())?;
        let actual = format!("{:x}", Sha256::digest(&staged_bytes));
        if !expected_sha256.eq_ignore_ascii_case(&actual) {
            return Err("The patched launcher failed its checksum.".into());
        }
        std::fs::write(staged, &staged_bytes).map_err(|e| e.to_string())?;
        Ok(())
    })();
    let _ = std::fs::remove_file(&patch_path);
    result
}

fn verify(path: &Path, size: u64, sha256: Option<&str>) -> Result<(), String> {
    let Some(expected) = sha256 else {
        return Ok(());
    };
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if size > 0 && bytes.len() as u64 != size {
        let _ = std::fs::remove_file(path);
        return Err("The downloaded launcher has the wrong size.".into());
    }
    let actual = format!("{:x}", Sha256::digest(&bytes));
    if !expected.eq_ignore_ascii_case(&actual) {
        let _ = std::fs::remove_file(path);
        return Err("The downloaded launcher failed its checksum. Try again.".into());
    }
    Ok(())
}

fn fetch_checksum(asset: &Asset, file: &str) -> Result<String, String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent(format!("SaturnLauncher/{}", RELEASE_VERSION))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            // The checksums are the root of trust for the update. Never
            // follow them away from the release hosts.
            if attempt.previous().len() >= 5 || !trusted_download(attempt.url().as_str()) {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|e| e.to_string())?;
    let response = client.get(&asset.url).send().map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("The checksums answered {}", response.status()));
    }
    let mut text = Vec::new();
    response
        .take(1024 * 1024)
        .read_to_end(&mut text)
        .map_err(|e| e.to_string())?;
    checksum_from_text(&String::from_utf8_lossy(&text), file)
        .ok_or_else(|| "The release checksums do not list this build.".to_string())
}

fn checksum_from_text(text: &str, file: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        (name == file && hash.len() == 64).then(|| hash.to_string())
    })
}

fn download(asset: &Asset, path: &Path, on_progress: &mut dyn FnMut(u64, u64)) -> Result<u64, String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent(format!("SaturnLauncher/{}", RELEASE_VERSION))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(900))
        .build()
        .map_err(|e| e.to_string())?;
    let mut response = client.get(&asset.url).send().map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("The download answered {}", response.status()));
    }
    let total = if asset.size > 0 {
        asset.size
    } else {
        response.content_length().unwrap_or(0)
    };
    let mut file =
        File::create(path).map_err(|e| format!("Could not write next to the launcher: {e}"))?;
    let mut done = 0u64;
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let read = response.read(&mut chunk).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        done += read as u64;
        if done > MAX_LAUNCHER_BYTES {
            drop(file);
            let _ = std::fs::remove_file(path);
            return Err("The update download is larger than the launcher limit.".into());
        }
        file.write_all(&chunk[..read])
            .map_err(|e| e.to_string())?;
        on_progress(done, total);
    }
    file.flush().map_err(|e| e.to_string())?;
    Ok(done)
}

fn file_name(exe: &Path) -> Result<String, String> {
    exe.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
        .ok_or_else(|| "The launcher file name is not valid UTF-8.".to_string())
}

/// Remove staging and backup files an interrupted or completed update left
/// beside `exe`.
pub fn cleanup_previous(exe: &Path) {
    if let (Ok(name), Some(dir)) = (file_name(exe), exe.parent()) {
        let _ = std::fs::remove_file(dir.join(format!("{name}.old")));
        let _ = std::fs::remove_file(dir.join(format!("{name}.update")));
        let _ = std::fs::remove_file(dir.join(format!("{name}.bsdiff")));
    }
}

/// Start the updated binary; the caller closes the launcher window.
pub fn restart(exe: &Path) -> Result<(), String> {
    std::process::Command::new(exe)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not start the updated launcher: {e}"))
}

fn version_parts(value: &str) -> Vec<u64> {
    value
        .trim_start_matches('v')
        .split('.')
        .map(|part| {
            let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse().unwrap_or(0)
        })
        .collect()
}

fn is_newer(latest: &str, current: &str) -> bool {
    let latest = version_parts(latest);
    let current = version_parts(current);
    for index in 0..latest.len().max(current.len()) {
        let a = latest.get(index).copied().unwrap_or(0);
        let b = current.get(index).copied().unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_compare_numerically() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("0.1.1", "0.1.0"));
        assert!(is_newer("v1.0", "0.9.9"));
        assert!(is_newer("0.10.0", "0.9.0"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(!is_newer("garbage", "0.1.0"));
    }

    #[test]
    fn release_parsing_picks_the_asset_for_this_arch() {
        let patch = patch_name().unwrap_or_default();
        let release = serde_json::json!({
            "tag_name": "v9.9.9",
            "html_url": "https://github.com/x/y/releases/tag/v9.9.9",
            "body": "## What's new\n- **Faster launches** and smoother first frames\n- `Auto Totem` now works on servers\n- Fixed a rare crash when resizing\n",
            "assets": [
                {"name": "Saturn-Launcher-other.exe", "browser_download_url": "https://github.com/x/y/a", "size": 1},
                {"name": asset_name().unwrap_or("none"), "browser_download_url": "https://github.com/x/y/b", "size": 42, "digest": "sha256:abc"},
                {"name": patch, "browser_download_url": "https://github.com/x/y/p", "size": 7, "digest": "sha256:def"},
                {"name": "Saturn-9.9.9-checksums.txt", "browser_download_url": "https://github.com/x/y/c", "size": 120}
            ]
        });
        let update = parse_release(&release).expect("newer release");
        assert_eq!(update.version, "9.9.9");
        assert_eq!(update.notes.len(), 3);
        assert_eq!(update.notes[0], "Faster launches and smoother first frames");
        assert_eq!(update.notes[1], "Auto Totem now works on servers");
        let asset = update.asset.expect("matching asset");
        assert_eq!(asset.size, 42);
        assert_eq!(asset.sha256.as_deref(), Some("abc"));
        assert!(asset.url.starts_with("https://github.com/"));
        let patch = update.patch.expect("patch asset");
        assert_eq!(patch.size, 7);
        assert!(update.checksums.is_some());
    }

    #[test]
    fn changelog_keeps_short_plain_bullets() {
        let body = "# Saturn 9.9.9\n\nA release.\n\n- **Faster** launches with [delta patches](https://example.com)\n* `Auto Totem` on servers\n- Fixed a rare crash\n- Fourth\n- Fifth\n- Sixth\n";
        let notes = changelog(body);
        assert_eq!(notes.len(), 5, "the popup never needs more than five");
        assert_eq!(notes[0], "Faster launches with delta patches");
        assert_eq!(notes[1], "Auto Totem on servers");
        assert_eq!(notes[2], "Fixed a rare crash");
    }

    #[test]
    fn checksums_text_lists_each_binary() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let text = format!("{a} *Saturn-Launcher-x64.exe\n{b}  Saturn-Launcher-ARM64.exe\n");
        assert_eq!(
            checksum_from_text(&text, "Saturn-Launcher-x64.exe").as_deref(),
            Some(a.as_str())
        );
        assert_eq!(
            checksum_from_text(&text, "Saturn-Launcher-ARM64.exe").as_deref(),
            Some(b.as_str())
        );
        assert_eq!(checksum_from_text(&text, "missing.exe"), None);
    }

    #[test]
    fn current_and_older_tags_never_offer_an_update() {
        let current = serde_json::json!({"tag_name": format!("v{}", current_version()), "assets": []});
        assert!(parse_release(&current).is_none());
        let older = serde_json::json!({"tag_name": "v0.0.1", "assets": []});
        assert!(parse_release(&older).is_none());
    }

    #[test]
    fn a_patch_update_is_verified_and_swapped_without_the_full_binary() {
        use std::io::{BufRead, BufReader};
        use std::net::TcpListener;

        let old: Vec<u8> = (0..96 * 1024).map(|i| (i % 251) as u8).collect();
        let mut new = old.clone();
        new.splice(20_000..20_500, (0..500).map(|i| (i % 13) as u8));
        new.extend_from_slice(b"new build marker");
        let mut patch_bytes = Vec::new();
        {
            let mut encoder =
                flate2::write::GzEncoder::new(&mut patch_bytes, flate2::Compression::default());
            bsdiff::diff(&old, &new, &mut encoder).unwrap();
            encoder.finish().unwrap();
        }
        let patch_len = patch_bytes.len() as u64;

        // Serves exactly one request: the patch. A full-binary request would
        // block here and fail the install, which is the point of the test.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            assert!(request.contains("/patch"), "unexpected request: {request}");
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
            }
            stream
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        patch_bytes.len()
                    )
                    .as_bytes(),
                )
                .unwrap();
            stream.write_all(&patch_bytes).unwrap();
        });

        let dir = std::env::temp_dir().join(format!("saturn-patch-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("saturn-launcher.exe");
        std::fs::write(&exe, &old).unwrap();
        let update = Update {
            version: "9.9.9".into(),
            url: "https://github.com/x/y/releases/tag/v9.9.9".into(),
            notes: Vec::new(),
            asset: Some(Asset {
                name: "full".into(),
                url: format!("http://{addr}/full"),
                size: new.len() as u64,
                sha256: Some(format!("{:x}", Sha256::digest(&new))),
            }),
            patch: Some(Asset {
                name: "patch".into(),
                url: format!("http://{addr}/patch"),
                size: patch_len,
                sha256: None,
            }),
            checksums: None,
        };
        let installed = install(&exe, &update, &mut |_, _| {}).expect("patch install");
        assert_eq!(std::fs::read(&installed).unwrap(), new);
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_foreign_patch_falls_back_to_the_full_download() {
        use std::io::{BufRead, BufReader};
        use std::net::TcpListener;
        use std::time::Instant;

        let old: Vec<u8> = (0..48 * 1024).map(|i| (i % 97) as u8).collect();
        let new: Vec<u8> = (0..48 * 1024).map(|i| (i % 89) as u8).collect();
        // A patch built from different bytes cannot reproduce the new binary.
        let mut patch_bytes = Vec::new();
        {
            let mut encoder =
                flate2::write::GzEncoder::new(&mut patch_bytes, flate2::Compression::default());
            bsdiff::diff(&new, &old, &mut encoder).unwrap();
            encoder.finish().unwrap();
        }
        let patch_len = patch_bytes.len() as u64;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let full = new.clone();
        let full_len = full.len() as u64;
        let server = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut served = 0;
            while served < 2 && Instant::now() < deadline {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let mut reader = BufReader::new(stream.try_clone().unwrap());
                        let mut request = String::new();
                        reader.read_line(&mut request).unwrap();
                        loop {
                            let mut line = String::new();
                            reader.read_line(&mut line).unwrap();
                            if line == "\r\n" {
                                break;
                            }
                        }
                        let body = if request.contains("/patch") {
                            &patch_bytes
                        } else {
                            &full
                        };
                        stream
                            .write_all(
                                format!(
                                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                    body.len()
                                )
                                .as_bytes(),
                            )
                            .unwrap();
                        stream.write_all(body).unwrap();
                        served += 1;
                    }
                    Err(ref error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Err(error) => panic!("accept failed: {error}"),
                }
            }
        });

        let dir = std::env::temp_dir().join(format!("saturn-fallback-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("saturn-launcher.exe");
        std::fs::write(&exe, &old).unwrap();
        let update = Update {
            version: "9.9.9".into(),
            url: "https://github.com/x/y/releases/tag/v9.9.9".into(),
            notes: Vec::new(),
            asset: Some(Asset {
                name: "full".into(),
                url: format!("http://{addr}/full"),
                size: full_len,
                sha256: Some(format!("{:x}", Sha256::digest(&new))),
            }),
            patch: Some(Asset {
                name: "patch".into(),
                url: format!("http://{addr}/patch"),
                size: patch_len,
                sha256: None,
            }),
            checksums: None,
        };
        let installed = install(&exe, &update, &mut |_, _| {}).expect("fallback install");
        assert_eq!(std::fs::read(&installed).unwrap(), new);
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
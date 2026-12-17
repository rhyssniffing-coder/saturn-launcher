//! Mods: what a profile has, and how a Fabric or NeoForge jar becomes one.
//!
//! The heavy work is done by `saturn-port-pack` (the engine's own porter): it reads
//! the jar, carries its blocks, items, recipes, loot, tags, models, textures and
//! worldgen into a content mod, and reports what it could not take. This module is
//! the launcher's side of that — finding the tool, running it off the UI thread,
//! and reading the verdict back — plus the enable switches the game reads from
//! `saturn-mods.txt`.
//!
//! A mod's *code* does not run. The porter says so per jar rather than letting a
//! half-loaded mod confuse the player.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

/// One mod as the game's own loader sees it: a folder with a manifest, or `.hmod`.
#[derive(Clone, Debug)]
pub struct Installed {
    pub id: String,
    pub title: String,
    pub enabled: bool,
    pub folder: PathBuf,
    /// Files in the mod, so a 1112-worldgen-file mod is not mistaken for an empty one.
    pub files: usize,
}

/// What the porter concluded about one jar.
#[derive(Clone, Debug, Default)]
pub struct Verdict {
    pub id: String,
    pub name: String,
    /// `works`, `partly`, `not yet`, `unread`, `does not run`.
    pub verdict: String,
    pub summary: String,
    pub ports: Vec<String>,
    pub skipped: Vec<String>,
    pub depends: Vec<String>,
}

/// The game's switch file and mod folder, beside its `options.txt`.
pub const LIST_FILE: &str = "saturn-mods.txt";
pub const MODS_DIR: &str = "saturn-mods";
pub const MANIFEST: &str = "saturn-mod.toml";

/// Where the porter is: beside the launcher, then the engine's build folder.
pub fn find_porter() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let mut tries = vec![
        dir.join("saturn-port-pack.exe"),
        dir.join("saturn-port-pack"),
        dir.join("..").join("saturn-port-pack.exe"),
    ];
    // The tree this was built in, so testing does not need an install.
    tries.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../saturn/target/release/saturn-port-pack.exe"),
    );
    tries
        .into_iter()
        .map(|p| p.canonicalize().unwrap_or(p))
        .find(|p| p.is_file())
}

/// `~/Downloads`, newest jars first: the folder a player who just got a mod has it in.
pub fn recent_jars(limit: usize) -> Vec<PathBuf> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(home.join("Downloads")) else {
        return Vec::new();
    };
    let mut jars: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .map(|e| e.eq_ignore_ascii_case("jar"))
                    .unwrap_or(false)
        })
        .collect();
    jars.sort_by(|a, b| {
        let t = |p: &PathBuf| p.metadata().and_then(|m| m.modified()).ok();
        t(b).cmp(&t(a))
    });
    jars.truncate(limit);
    jars
}

/// The mods this profile holds, in the order the game lists them.
pub fn installed(instance: &Path) -> Vec<Installed> {
    let enabled = enabled_set(instance);
    let dir = instance.join(MODS_DIR);
    let mut out = Vec::new();
    if crate::instances::reject_links(&dir).is_err() {
        return out;
    }
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if crate::instances::reject_links(&path).is_err() {
            continue;
        }
        let folder = path.is_dir();
        let hmod = path.extension().map(|e| e == "hmod").unwrap_or(false);
        if !(folder && path.join(MANIFEST).is_file()) && !hmod {
            continue;
        }
        let id = manifest_value(&path, "id").unwrap_or_else(|| {
            if folder {
                entry.file_name().to_string_lossy().to_string()
            } else {
                path.file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default()
            }
        });
        out.push(Installed {
            title: manifest_value(&path, "name").unwrap_or_else(|| id.clone()),
            files: count_files(&path),
            enabled: enabled.contains(&id),
            id,
            folder: path,
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// The `name` line of a manifest, so the page shows "Towns and Towers" not an id.
fn manifest_value(mod_path: &Path, wanted: &str) -> Option<String> {
    let mut text = String::new();
    if mod_path.is_dir() {
        std::fs::File::open(mod_path.join(MANIFEST))
            .ok()?
            .take(1 << 20)
            .read_to_string(&mut text)
            .ok()?;
    } else {
        let file = std::fs::File::open(mod_path).ok()?;
        let mut archive = zip::ZipArchive::new(file).ok()?;
        archive
            .by_name(MANIFEST)
            .ok()?
            .take(1 << 20)
            .read_to_string(&mut text)
            .ok()?;
    }
    text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == wanted).then(|| value.trim().trim_matches('"').to_owned())
    })
}

fn count_files(mod_path: &Path) -> usize {
    if mod_path.is_file() {
        return 1;
    }
    let mut stack = vec![(mod_path.to_path_buf(), 0u8)];
    let mut n = 0;
    while let Some((dir, depth)) = stack.pop() {
        if depth > 32 || n >= 100_000 || crate::instances::reject_links(&dir).is_err() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if crate::instances::reject_links(&path).is_err() {
                continue;
            }
            if path.is_dir() {
                stack.push((path, depth + 1));
            } else {
                n += 1;
            }
        }
    }
    n
}

/// The ids the game is told to load.
pub fn enabled_set(instance: &Path) -> std::collections::BTreeSet<String> {
    read_lines(instance)
        .iter()
        .filter_map(|line| line.split_once(':'))
        .filter(|(_, value)| value.trim() == "true")
        .map(|(key, _)| key.trim().trim_start_matches("mod.").to_owned())
        .collect()
}

fn read_lines(instance: &Path) -> Vec<String> {
    std::fs::read_to_string(instance.join(LIST_FILE))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .filter(|l| !l.trim().is_empty())
        .collect()
}

/// Turn one mod on or off, leaving the file's other lines alone.
pub fn set_enabled(instance: &Path, id: &str, on: bool) -> Result<(), String> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err("Invalid mod id".into());
    }
    std::fs::create_dir_all(instance).map_err(|e| e.to_string())?;
    let key = format!("mod.{id}");
    let mut lines = read_lines(instance);
    let want = format!("{key}:{}", if on { "true" } else { "false" });
    match lines
        .iter_mut()
        .find(|l| l.split_once(':').is_some_and(|(k, _)| k.trim() == key))
    {
        Some(line) => *line = want,
        None => lines.push(want),
    }
    lines.sort();
    let text = format!("{}\n", lines.join("\n"));
    std::fs::write(instance.join(LIST_FILE), text)
        .map_err(|e| format!("{}: {e}", instance.join(LIST_FILE).display()))
}

/// Take a mod out of the profile. Its files go; the switch line stays as `false`,
/// because a missing line means "the player never turned it on" and that is a
/// different thing from "they removed it".
pub fn remove(instance: &Path, mod_path: &Path) -> Result<(), String> {
    if !mod_path.starts_with(instance.join(MODS_DIR)) {
        return Err(format!(
            "{} is not a mod of this profile",
            mod_path.display()
        ));
    }
    let result = if mod_path.is_dir() {
        std::fs::remove_dir_all(mod_path)
    } else {
        std::fs::remove_file(mod_path)
    };
    result.map_err(|e| format!("{}: {e}", mod_path.display()))
}

/// Run the porter on one jar and install the result into `instance`. Lines come
/// back as they are printed, so the page can show progress rather than a spinner.
pub fn port(
    porter: &Path,
    jar: &Path,
    instance: &Path,
    resources: Option<&Path>,
    mut on_line: impl FnMut(String),
) -> Result<Verdict, String> {
    if !jar.is_file() {
        return Err(format!("{} is not a file", jar.display()));
    }
    static JOB: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let base = instance.join(".port-work");
    std::fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    let work = loop {
        let n = JOB.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let candidate = base.join(format!("import-{}-{n}", std::process::id()));
        if !candidate.exists() {
            break candidate;
        }
    };
    let mut cmd = std::process::Command::new(porter);
    cmd.arg("import-one")
        .arg(jar)
        .arg(&work)
        .arg("--install")
        .arg(instance)
        .arg("--offline");
    if let Some(r) = resources {
        cmd.arg("--resources").arg(r);
    }
    run_and_wait(&mut cmd, &mut on_line)?;

    // The installed bytes are the exact carrier this assessment produced.
    let report = work.join("check.json");
    let mut out = read_verdict(&report).ok_or_else(|| {
        format!(
            "Missing or invalid compatibility report: {}",
            report.display()
        )
    })?;
    if out.id.is_empty() {
        out.id = jar
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
    }
    Ok(out)
}

fn run_and_wait(
    cmd: &mut std::process::Command,
    on_line: &mut impl FnMut(String),
) -> Result<(), String> {
    let mut child = cmd
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not run {}: {e}", cmd.get_program().to_string_lossy()))?;
    let (sender, receiver) = std::sync::mpsc::sync_channel::<String>(128);
    let mut readers = Vec::new();
    let streams: Vec<(Box<dyn Read + Send>, bool)> = vec![
        (
            Box::new(child.stdout.take().ok_or("Missing porter stdout")?),
            false,
        ),
        (
            Box::new(child.stderr.take().ok_or("Missing porter stderr")?),
            true,
        ),
    ];
    for (stream, stderr) in streams {
        let sender = sender.clone();
        readers.push(std::thread::spawn(move || {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                let line: String = line.chars().take(8192).collect();
                if sender
                    .send(if stderr { format!("! {line}") } else { line })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }
    drop(sender);
    let mut tail = "no output".to_owned();
    for line in receiver {
        on_line(line.clone());
        tail = line;
    }
    for reader in readers {
        let _ = reader.join();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("the porter stopped: {tail}"));
    }
    Ok(())
}

fn read_verdict(path: &Path) -> Option<Verdict> {
    let text = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let list = |key: &str| -> Vec<String> {
        value
            .get(key)
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    let id = value.get("mod_id")?.as_str()?.to_owned();
    Some(Verdict {
        id,
        name: value
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned(),
        verdict: value
            .get("verdict")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned(),
        summary: value
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned(),
        ports: list("ports"),
        skipped: list("skipped"),
        depends: list("depends"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("saturn-mods-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fake_mod(instance: &Path, id: &str, files: usize) {
        let dir = instance.join(MODS_DIR).join(id);
        std::fs::create_dir_all(dir.join("data").join(id)).unwrap();
        std::fs::write(
            dir.join(MANIFEST),
            format!("id = \"{id}\"\nname = \"{id} Test\"\nversion = \"1\"\napi = \"0.2\"\nside = \"both\"\ncapabilities = [\"registries\"]\nnamespaces = [\"{id}_ns\"]\n"),
        )
        .unwrap();
        for n in 0..files {
            std::fs::write(dir.join("data").join(id).join(format!("{n}.json")), "{}").unwrap();
        }
    }

    #[test]
    fn a_folder_with_a_manifest_is_a_mod_and_the_switch_round_trips() {
        let dir = scratch("list");
        fake_mod(&dir, "demo", 3);
        let found = installed(&dir);
        assert_eq!(
            found.len(),
            1,
            "the manifest folder was not found: {found:?}"
        );
        assert_eq!(found[0].id, "demo");
        assert_eq!(
            found[0].title, "demo Test",
            "the page should show the mod's own name"
        );
        assert_eq!(found[0].files, 4, "the three data files and the manifest");
        assert!(!found[0].enabled, "every mod starts off, as the game says");

        set_enabled(&dir, "demo", true).unwrap();
        assert!(enabled_set(&dir).contains("demo"));
        assert_eq!(
            std::fs::read_to_string(dir.join(LIST_FILE)).unwrap().trim(),
            "mod.demo:true"
        );
        set_enabled(&dir, "demo", false).unwrap();
        assert!(!enabled_set(&dir).contains("demo"));
        // Turning it back on does not add a second line.
        set_enabled(&dir, "demo", true).unwrap();
        set_enabled(&dir, "demo", true).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join(LIST_FILE))
                .unwrap()
                .matches("mod.demo")
                .count(),
            1
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn junk_in_the_mods_folder_is_not_a_mod() {
        let dir = scratch("junk");
        std::fs::create_dir_all(dir.join(MODS_DIR).join("notamod")).unwrap();
        std::fs::write(dir.join(MODS_DIR).join("readme.txt"), "x").unwrap();
        std::fs::write(dir.join(MODS_DIR).join("leftover.jar"), "x").unwrap();
        assert!(installed(&dir).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn removing_reaches_only_into_this_profile() {
        let dir = scratch("remove");
        fake_mod(&dir, "gone", 1);
        let outside = dir.parent().unwrap().join("definitely-not-a-mod");
        std::fs::create_dir_all(&outside).unwrap();
        assert!(remove(&dir, &outside).is_err());
        assert!(outside.exists());
        remove(&dir, &dir.join(MODS_DIR).join("gone")).unwrap();
        assert!(!dir.join(MODS_DIR).join("gone").exists());
        std::fs::remove_dir_all(&outside).ok();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_porter_is_found_or_said_missing() {
        // Either the real tool is beside the launcher and this is a path, or it is
        // not and the page must say so instead of failing silently.
        match find_porter() {
            Some(p) => assert!(p.is_file(), "{p:?} was reported but is not there"),
            None => {}
        }
    }

    #[test]
    fn a_missing_jar_is_refused_before_anything_runs() {
        let dir = scratch("nojar");
        let err = port(
            Path::new("saturn-port-pack.exe"),
            &dir.join("nope.jar"),
            &dir,
            None,
            |_| {},
        )
        .unwrap_err();
        assert!(err.contains("not a file"), "{err}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_verdict_file_is_read_as_the_porter_writes_it() {
        let dir = scratch("verdict");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("check.json"),
            r#"{"mod_id":"t_and_t","name":"Towns and Towers","version":"1.13.3","loader":"fabric","verdict":"partly","summary":"1112 worldgen files port","ports":["1112 worldgen files"],"skipped":["1 library"],"depends":["cristellib"]}"#,
        )
        .unwrap();
        let v = read_verdict(&dir.join("check.json")).unwrap();
        assert_eq!(v.id, "t_and_t");
        assert_eq!(v.verdict, "partly");
        assert_eq!(v.ports, ["1112 worldgen files"]);
        assert_eq!(v.depends, ["cristellib"]);
        std::fs::remove_dir_all(&dir).ok();
    }
}

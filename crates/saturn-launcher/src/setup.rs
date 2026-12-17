//! `saturn-setup.exe` — installs Saturn Launcher for the current user.
//!
//! It copies the launcher, the command-line tool and the icon from its own
//! folder into `%LOCALAPPDATA%\Programs\Saturn`, writes the config that sits
//! beside them, and creates a Desktop and a Start Menu shortcut.
//!
//! It deliberately installs no game files. The engine binary is copied only if
//! it is sitting next to the setup program, and nothing that belongs to Mojang —
//! assets, sounds, the client jar, or anything prepared from them — is bundled,
//! so a setup folder can be handed to someone else without shipping the game.

use std::path::{Path, PathBuf};
use std::process::Command;

const PAYLOAD: &[&str] = &[
    "saturn-launcher.exe",
    "saturn.exe",
    "saturn.ico",
    "launcher.json",
    "saturn-client.exe",
    // The mod porter: a Fabric or NeoForge jar the player drops in is turned into
    // a content mod by this, so the Mods page needs it beside the launcher.
    "saturn-port-pack.exe",
];

fn main() {
    println!("Saturn Launcher");
    println!("--------------");
    if let Err(e) = run() {
        eprintln!();
        eprintln!("setup failed");
        eprintln!("  {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let here = std::env::current_exe()
        .map_err(|e| format!("could not locate this program: {e}"))?
        .parent()
        .ok_or_else(|| "setup program has no parent folder".to_string())?
        .to_path_buf();

    let target = install_dir();
    std::fs::create_dir_all(&target)
        .map_err(|e| format!("could not create {}: {e}", target.display()))?;
    println!("installing into {}", target.display());

    let mut copied = Vec::new();
    for name in PAYLOAD {
        let from = here.join(name);
        if !from.is_file() {
            if *name == "saturn-client.exe" {
                println!("  skipped saturn-client.exe (not beside setup; the launcher will find it)");
            }
            continue;
        }
        let to = target.join(name);
        // Never replace something newer with something older. This bit me once:
        // a stale engine bundled next to setup silently overwrote a fresh build
        // and the launcher then pointed at it.
        if is_newer(&to, &from) {
            println!("  kept newer installed {name}");
            continue;
        }
        copy(&from, &to)?;
        copied.push(name.to_string());
        println!("  {name}");
    }
    if copied.iter().any(|c| c == "saturn-client.exe") || target.join("saturn-client.exe").is_file() {
        // The engine binary is (or already was) installed, so point the config at
        // the copy rather than at whatever tree it was built in.
        rewrite_client_path(&target)?;
    }

    let launcher = target.join("saturn-launcher.exe");
    if !launcher.is_file() {
        return Err("saturn-launcher.exe was not beside setup.exe — nothing to install".into());
    }

    let icon = target.join("saturn.ico");
    let desktop = known_folder("Desktop");
    let start_menu = known_folder("StartMenuPrograms").join("Saturn");
    let _ = std::fs::create_dir_all(&start_menu);

    let mut made = Vec::new();
    for dir in [desktop, start_menu] {
        let link = dir.join("Saturn Launcher.lnk");
        match shortcut(&link, &launcher, &target, &icon) {
            Ok(()) => {
                made.push(link.display().to_string());
                println!("  shortcut {}", link.display());
            }
            Err(e) => println!("  could not create {}: {e}", link.display()),
        }
    }
    if made.is_empty() {
        return Err("no shortcut could be created".into());
    }

    println!("\nSaturn Launcher is installed.");
    println!("  run it:  {}", launcher.display());
    println!("  config:  {}", target.join("launcher.json").display());
    Ok(())
}

fn install_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| dirs::data_local_dir())
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Programs").join("Saturn")
}

/// `known folder` lookups that do not need the shell: Desktop and the per-user
/// Start Menu Programs folder both sit under a path we can derive.
fn known_folder(which: &str) -> PathBuf {
    match which {
        "Desktop" => {
            let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
            let desktop = home.join("Desktop");
            if desktop.is_dir() {
                return desktop;
            }
            // OneDrive-redirected Desktop.
            if let Some(one) = std::env::var_os("OneDrive") {
                let od = PathBuf::from(one).join("Desktop");
                if od.is_dir() {
                    return od;
                }
            }
            desktop
        }
        "StartMenuPrograms" => {
            let appdata = std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .or_else(dirs::config_dir)
                .unwrap_or_else(|| PathBuf::from("."));
            appdata.join("Microsoft").join("Windows").join("Start Menu").join("Programs")
        }
        _ => PathBuf::from("."),
    }
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::copy(from, to).map_err(|e| format!("{} -> {}: {e}", from.display(), to.display()))?;
    Ok(())
}

/// True when `candidate` exists and was written after `source`.
fn is_newer(candidate: &Path, source: &Path) -> bool {
    let Ok(c_time) = candidate.metadata().and_then(|m| m.modified()) else {
        return false;
    };
    let Ok(s_time) = source.metadata().and_then(|m| m.modified()) else {
        return false;
    };
    candidate.exists() && c_time > s_time
}

/// Rewrite only the `client` key, so the rest of the shipped config survives.
fn rewrite_client_path(target: &Path) -> Result<(), String> {
    let path = target.join("launcher.json");
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(()) };
    let mut value: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let client = target.join("saturn-client.exe").display().to_string();
    // serde_json escapes the backslashes; pre-escaping here produced a doubled
    // `C:\\Users\\...` path that only worked because Windows forgives it.
    value["client"] = serde_json::Value::String(client);
    std::fs::write(&path, serde_json::to_string_pretty(&value).unwrap())
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Creates a .lnk through PowerShell's shell COM object. Rust would need the
/// `windows` crate and an IShellLink build to do this directly; shelling out
/// keeps the installer to std alone and works on every Windows 10/11 box.
fn shortcut(link: &Path, target: &Path, workdir: &Path, icon: &Path) -> Result<(), String> {
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');\
         $s.TargetPath='{}'; $s.WorkingDirectory='{}'; $s.IconLocation='{},0';\
         $s.Description='Saturn Launcher'; $s.Save()",
        ps_escape(&link.display().to_string()),
        ps_escape(&target.display().to_string()),
        ps_escape(&workdir.display().to_string()),
        ps_escape(&icon.display().to_string()),
    );
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| format!("powershell: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(())
}

fn ps_escape(text: &str) -> String {
    text.replace('\'', "''")
}

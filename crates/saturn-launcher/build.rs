//! Gives `saturn-launcher.exe` the Saturn icon and file metadata, so Explorer, the
//! task bar and Alt-Tab all show the launcher rather than a generic Rust binary.
//!
//! `winresource` normally locates the Windows SDK by querying the registry with
//! `reg.exe`. That lookup is skipped entirely when `RC_PATH` names the resource
//! compiler, so the script finds `rc.exe` on disk first and hands it over. No
//! registry access, no shelling out to `reg`.
//!
//! Embedding is best effort: a machine with no SDK still gets a working
//! launcher, just without the icon. `SATURN_SKIP_RESOURCES=1` skips it outright.
fn main() {
    bundle_native_runtime().expect("could not package the Saturn auto-setup runtime");
    println!("cargo:rerun-if-env-changed=SATURN_SKIP_RESOURCES");

    if std::env::var_os("SATURN_SKIP_RESOURCES").is_some_and(|v| v != "0" && v != "") {
        println!("cargo:warning=SATURN_SKIP_RESOURCES set; not embedding Windows resources");
        return;
    }

    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        let ico = format!("{dir}/../../SaturnLauncher/saturn.ico");
        println!("cargo:rerun-if-changed={ico}");

        if std::env::var_os("RC_PATH").is_none() {
            match find_rc() {
                Some(rc) => {
                    // SAFETY: the build script is single-threaded here, and nothing
                    // else reads the environment before `WindowsResource::new`.
                    unsafe { std::env::set_var("RC_PATH", &rc) };
                }
                None => {
                    println!(
                        "cargo:warning=no rc.exe found; skipping the icon and file metadata. \
                         Set RC_PATH to your Windows SDK rc.exe, or SATURN_SKIP_RESOURCES=1 to silence"
                    );
                    return;
                }
            }
        }

        let mut resource = winresource::WindowsResource::new();
        if std::path::Path::new(&ico).is_file() {
            resource.set_icon(&ico);
        }
        resource.set("ProductName", "Saturn Launcher");
        resource.set("FileDescription", "Saturn Launcher");
        resource.set("OriginalFilename", "saturn-launcher.exe");

        if let Err(e) = resource.compile() {
            println!("cargo:warning=skipping Windows resources (icon/metadata): {e}");
        }
    }
}

/// Ship our own runtime, not a link to the developer's checkout or another fork.
/// Minecraft jars, resources, saves and settings are deliberately never included.
fn bundle_native_runtime() -> Result<(), Box<dyn std::error::Error>> {
    use sha2::{Digest, Sha256};
    use std::io::Write;
    use std::path::PathBuf;

    let package = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let workspace = package.join("../..");
    let engine = workspace.join("saturn");
    let output = PathBuf::from(std::env::var("OUT_DIR")?).join("saturn-runtime.zip");
    println!("cargo:rerun-if-env-changed=SATURN_BUNDLE_CLIENT");
    println!("cargo:rerun-if-env-changed=SATURN_BUNDLE_EXPORTERS");
    let windows = std::env::var("CARGO_CFG_TARGET_OS")? == "windows";
    let client_name = if windows { "saturn-client.exe" } else { "saturn-client" };
    let supplied = std::env::var_os("SATURN_BUNDLE_CLIENT").filter(|v| !v.is_empty());
    let candidates = if let Some(path) = supplied {
        vec![PathBuf::from(path)]
    } else {
        vec![
            engine.join("target/fast").join(client_name),
            engine.join("target/release").join(client_name),
            workspace.join("SaturnLauncher").join(client_name),
        ]
    };
    for candidate in &candidates {
        println!("cargo:rerun-if-changed={}", candidate.display());
    }
    let client = candidates.into_iter().find(|path| path.is_file());
    let mut files = Vec::new();
    let lock_path = engine.join("research-lock.json");
    let lock: serde_json::Value = serde_json::from_slice(&std::fs::read(&lock_path)?)?;
    let game_version = lock["minecraft"]["version"].as_str().ok_or("missing pinned game version")?;
    files.push(("research-lock.json".to_string(), lock_path));
    let parity = "mods/saturn/src/test/java/dev/saturnlab/parity";
    let source_parity = if engine.join(parity).is_dir() {
        engine.join(parity)
    } else {
        engine.join("mods/saturn/src/test/java/dev/saturnlab/parity")
    };
    for entry in std::fs::read_dir(source_parity)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "java") {
            files.push((format!("{parity}/{}", path.file_name().unwrap().to_string_lossy()), path));
        }
    }
    files.push((
        "crates/saturn-prepare/src/exporters.rs".to_string(),
        engine.join("crates/saturn-prepare/src/exporters.rs"),
    ));
    if let Some(exporters) = std::env::var_os("SATURN_BUNDLE_EXPORTERS").filter(|v| !v.is_empty()) {
        let exporters = PathBuf::from(exporters);
        let manifest_path = exporters.join("manifest.json");
        let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest_path)?)?;
        for (name, digest) in manifest["classes"].as_object().ok_or("exporter classes missing")? {
            if !(name.starts_with("server/dev/saturnlab/parity/")
                || name.starts_with("client/dev/saturnlab/parity/"))
                || name.contains("..") || name.contains('\\') || !name.ends_with(".class")
            {
                return Err(format!("non-Saturn class in exporter bundle: {name}").into());
            }
            let path = exporters.join(name);
            let actual = format!("{:x}", Sha256::digest(std::fs::read(&path)?));
            if digest.as_str() != Some(actual.as_str()) {
                return Err(format!("damaged exporter class: {name}").into());
            }
            files.push((format!("exporters/{name}"), path));
        }
        files.push(("exporters/manifest.json".to_string(), manifest_path));
    }
    if let Some(client) = &client {
        files.push((client_name.to_string(), client.clone()));
        // Only explicitly packaged dependencies beside the selected native binary.
        for entry in std::fs::read_dir(client.parent().ok_or("client has no directory")?)? {
            let path = entry?.path();
            if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("dll")) {
                files.push((path.file_name().unwrap().to_string_lossy().into_owned(), path));
            }
        }
    } else {
        println!("cargo:warning=no Saturn client to bundle; set SATURN_BUNDLE_CLIENT for a distributable launcher");
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut entries = serde_json::Map::new();
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(6));
    for (name, path) in files {
        println!("cargo:rerun-if-changed={}", path.display());
        let bytes = std::fs::read(&path)?;
        entries.insert(name.clone(), serde_json::json!({
            "sha256": format!("{:x}", Sha256::digest(&bytes)), "size": bytes.len()
        }));
        archive.start_file(name, options)?;
        archive.write_all(&bytes)?;
    }
    archive.start_file("saturn-bundle.json", options)?;
    archive.write_all(&serde_json::to_vec(&serde_json::json!({
        "schema": 1, "minecraft": game_version, "client": client.map(|_| client_name),
        "files": entries
    }))?)?;
    let bytes = archive.finish()?.into_inner();
    println!("cargo:rustc-env=SATURN_BUNDLE_SHA256={:x}", Sha256::digest(&bytes));
    println!("cargo:rustc-env=SATURN_BUNDLE_MINECRAFT={game_version}");
    if std::fs::read(&output).ok().as_deref() != Some(bytes.as_slice()) {
        std::fs::write(&output, bytes)?;
    }
    Ok(())
}

/// Newest `rc.exe` under the standard Windows SDK roots, preferring the host
/// architecture. Returns the full path, which `winresource` reduces to its folder.
#[cfg(windows)]
fn find_rc() -> Option<std::path::PathBuf> {
    const ARCHES: [&str; 3] = ["x64", "arm64", "x86"];
    let mut roots = Vec::new();
    for base in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(dir) = std::env::var_os(base) {
            roots.push(std::path::PathBuf::from(dir).join("Windows Kits/10/bin"));
        }
    }

    let mut found: Vec<(Vec<u32>, std::path::PathBuf)> = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(&root) else { continue };
        for entry in entries.flatten() {
            let version = entry.file_name().to_string_lossy().to_string();
            let parts: Vec<u32> = version.split('.').filter_map(|p| p.parse().ok()).collect();
            for arch in ARCHES {
                let rc = entry.path().join(arch).join("rc.exe");
                if rc.is_file() {
                    found.push((parts.clone(), rc));
                }
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().next().map(|(_, path)| path)
}

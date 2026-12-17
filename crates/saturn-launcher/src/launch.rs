//! Turning a resolved version into a command line, then running it.
//!
//! The argument templates are Mojang's: `${auth_player_name}` and friends get
//! substituted from a context, and entries that are `{"rules": [...], "value":
//! ...}` are conditional. Getting the substitution wrong produces a JVM that
//! starts and immediately dies with a stack trace nobody can read, so the
//! builder is deliberately explicit.

use crate::auth;
use crate::version::{ResolvedVersion, Rule, rules_allow_with};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

#[derive(Debug, Clone)]
pub struct LaunchProfile {
    pub username: String,
    pub version_id: String,
    pub game_dir: PathBuf,
    pub assets_dir: PathBuf,
    pub asset_index: String,
    pub classpath: Vec<PathBuf>,
    pub natives_dir: PathBuf,
    /// `host:port`, or empty to land on the title screen.
    pub server: Option<String>,
    pub memory_mb: u32,
    pub width: u32,
    pub height: u32,
    pub demo: bool,
    /// `--userType`. Vanilla accepts `legacy`, `mojang` or `msa`; the value
    /// decides how the client treats the session, and getting it wrong can
    /// drop the game into demo mode.
    pub user_type: String,
    /// `--accessToken`. Any non-empty value works offline, but an empty one is
    /// not the same as a fake one.
    pub access_token: String,
    /// Extra JVM arguments from the saved config, applied before the version's
    /// own so a profile flag still wins.
    pub extra_jvm_args: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    #[error("no Java runtime found for this version")]
    NoJava,
    #[error("version is missing {0} files; run a repair first")]
    MissingFiles(usize),
    #[error("could not start the game: {0}")]
    Spawn(String),
    #[error("could not prepare natives: {0}")]
    Natives(String),
    #[error("{0}")]
    Runtime(String),
}

/// Substitute `${...}` placeholders. Unknown keys are left alone so a broken
/// template is visible rather than silently blank.
fn substitute(mut template: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = String::with_capacity(template.len());
    while let Some((before, rest)) = template.split_once("${") {
        out.push_str(before);
        let Some((key, after)) = rest.split_once('}') else {
            out.push_str("${");
            out.push_str(rest);
            return out;
        };
        if let Some(value) = vars.get(key) {
            out.push_str(value);
        } else {
            out.push_str("${");
            out.push_str(key);
            out.push('}');
        }
        template = after;
    }
    out.push_str(template);
    out
}

fn build_vars(profile: &LaunchProfile, version: &ResolvedVersion) -> HashMap<&'static str, String> {
    let mut vars: HashMap<&'static str, String> = HashMap::new();
    let uuid = auth::offline_uuid_undashed(&profile.username);

    vars.insert("auth_player_name", profile.username.clone());
    vars.insert("version_name", profile.version_id.clone());
    vars.insert(
        "game_directory",
        profile.game_dir.to_string_lossy().to_string(),
    );
    vars.insert(
        "assets_root",
        profile.assets_dir.to_string_lossy().to_string(),
    );
    let virtual_assets = profile.assets_dir.join("virtual").join(&profile.asset_index);
    vars.insert("game_assets", if virtual_assets.is_dir() { virtual_assets } else { profile.assets_dir.clone() }.to_string_lossy().to_string());
    vars.insert("assets_index_name", profile.asset_index.clone());
    vars.insert("auth_uuid", uuid.clone());
    vars.insert("auth_access_token", profile.access_token.clone());
    vars.insert(
        "auth_session",
        format!("token:{}:{uuid}", profile.access_token),
    );
    vars.insert("user_type", profile.user_type.clone());
    vars.insert("version_type", version.version_type.clone());
    vars.insert("user_properties", "{}".to_string());
    vars.insert("clientid", String::new());
    vars.insert("auth_xuid", String::new());
    vars.insert("resolution_width", profile.width.to_string());
    vars.insert("resolution_height", profile.height.to_string());
    vars.insert(
        "natives_directory",
        profile.natives_dir.to_string_lossy().to_string(),
    );
    vars.insert("launcher_name", "saturn-launcher".to_string());
    vars.insert(
        "launcher_version",
        crate::update::RELEASE_VERSION.to_string(),
    );
    vars.insert("classpath", String::new());
    vars
}

/// Which of Mojang's optional features this launch actually turns on. A gated
/// argument is only emitted when its feature is listed here, so a feature that
/// is not enabled contributes nothing — including `--demo`.
fn enabled_features(profile: &LaunchProfile) -> BTreeSet<String> {
    let mut features = BTreeSet::new();
    if profile.demo {
        features.insert("is_demo_user".to_string());
    }
    if profile.width > 0 && profile.height > 0 {
        features.insert("has_custom_resolution".to_string());
    }
    features
}

/// Expand a Mojang argument array: plain strings get substituted, objects are
/// gated on their rules and features.
fn expand_args(
    args: &[serde_json::Value],
    vars: &HashMap<&str, String>,
    features: &BTreeSet<String>,
) -> Vec<String> {
    let mut out = Vec::new();
    for arg in args {
        match arg {
            serde_json::Value::String(s) => out.push(substitute(s, vars)),
            serde_json::Value::Object(map) => {
                let rules = match map.get("rules") {
                    None => Vec::new(),
                    Some(raw) => match serde_json::from_value::<Vec<Rule>>(raw.clone()) {
                        Ok(rules) => rules,
                        // A gate we cannot read is a gate we cannot honour; the
                        // game is better off without the argument than guessing.
                        Err(e) => {
                            eprintln!("saturn-launcher: skipping gated argument {arg}: {e}");
                            continue;
                        }
                    },
                };
                if !rules_allow_with(Some(&rules), features) {
                    continue;
                }
                let parts: Vec<String> = match map.get("value") {
                    Some(serde_json::Value::String(s)) => vec![substitute(s, vars)],
                    Some(serde_json::Value::Array(items)) => items
                        .iter()
                        .filter_map(|item| item.as_str())
                        .map(|s| substitute(s, vars))
                        .collect(),
                    _ => Vec::new(),
                };
                // A flag whose value never resolved would swallow the next
                // argument, so the whole group goes.
                if parts.iter().any(|p| p.contains("${") || p.is_empty()) {
                    continue;
                }
                out.extend(parts);
            }
            _ => {}
        }
    }
    out
}

/// JVM defaults for a game client: G1 with short pauses, parallel reference
/// processing and a young generation sized for chunk streaming. These are the
/// flags the community has settled on (Aikar's); an explicit `-XX:` in the
/// player's own arguments turns them off.
const TUNING_FLAGS: &[&str] = &[
    "-XX:+UseG1GC",
    "-XX:+ParallelRefProcEnabled",
    "-XX:MaxGCPauseMillis=200",
    "-XX:+UnlockExperimentalVMOptions",
    "-XX:+DisableExplicitGC",
    "-XX:G1NewSizePercent=30",
    "-XX:G1MaxNewSizePercent=40",
    "-XX:G1HeapRegionSize=8M",
    "-XX:G1ReservePercent=20",
    "-XX:G1HeapWastePercent=5",
    "-XX:G1MixedGCCountTarget=4",
    "-XX:InitiatingHeapOccupancyPercent=15",
    "-XX:G1MixedGCLiveThresholdPercent=90",
    "-XX:G1RSetUpdatingPauseTimePercent=5",
    "-XX:SurvivorRatio=32",
    "-XX:+PerfDisableSharedMem",
    "-XX:MaxTenuringThreshold=1",
    "-Dusing.aikars.flags=https://mcflags.emc.gs",
    "-Daikars.new.flags=true",
];

/// Build the full argument vector, excluding the java binary itself.
pub fn build_command(profile: &LaunchProfile, version: &ResolvedVersion) -> Vec<String> {
    let mut vars = build_vars(profile, version);
    let features = enabled_features(profile);
    let classpath = profile
        .classpath
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join(if cfg!(windows) { ";" } else { ":" });
    vars.insert("classpath", classpath);

    let mut args: Vec<String> = Vec::new();

    let mem = profile.memory_mb.clamp(256, 65_536);
    if !profile.extra_jvm_args.iter().any(|a| a.starts_with("-Xmx")) {
        args.push(format!("-Xmx{mem}M"));
    }
    if !profile.extra_jvm_args.iter().any(|a| a.starts_with("-Xms")) {
        // Let the heap grow instead of committing half the maximum at startup.
        args.push(format!("-Xms{}M", (mem / 8).clamp(128, 512).min(mem)));
    }
    // G1 tuning: fewer long pauses and less GC work while chunks stream in.
    // An explicit `-XX:` argument means the player has their own setup, so
    // nothing here overrides it.
    if !profile.extra_jvm_args.iter().any(|a| a.starts_with("-XX:")) {
        args.extend(TUNING_FLAGS.iter().map(|flag| (*flag).to_string()));
    }
    args.extend(profile.extra_jvm_args.iter().cloned());

    if version.arguments.jvm.is_empty() {
        // Pre-1.13 profiles carry no jvm array; supply the minimum.
        args.push("-Djava.library.path=${natives_directory}".to_string());
        args.push("-cp".to_string());
        args.push("${classpath}".to_string());
        let expanded: Vec<String> = args.iter().map(|a| substitute(a, &vars)).collect();
        args = expanded;
    } else {
        let jvm = expand_args(&version.arguments.jvm, &vars, &features);
        args.extend(jvm);
    }

    args.push(version.main_class.clone());

    if let Some(legacy) = &version.legacy_arguments {
        let split = legacy
            .split_whitespace()
            .map(|t| substitute(t, &vars))
            .collect::<Vec<_>>();
        args.extend(split);
    } else {
        let game = expand_args(&version.arguments.game, &vars, &features);
        args.extend(game);
    }

    // Server auto-connect. Vanilla accepts these as extra game arguments.
    if let Some(server) = &profile.server {
        let (host, port) = match server.split_once(':') {
            Some((h, p)) => (h.to_string(), p.to_string()),
            None => (server.clone(), "25565".to_string()),
        };
        args.push("--server".into());
        args.push(host);
        args.push("--port".into());
        args.push(port);
    }

    // `--demo` never appears here: `is_demo_user` is only in the feature set
    // when the profile asks for a demo, and the gate does the rest.

    args
}

/// Find a Java runtime that can run this version.
///
/// `game_dir` is only one of the places to look, and under the store layout it
/// is usually not where the runtimes are: Mojang keeps its bundled JREs beside
/// the real `.minecraft`, and a launcher that only searches its own folder finds
/// nothing and reports "no Java runtime" for a machine that has four. So the
/// roots are: this game dir, any detected `.minecraft`, `JAVA_HOME`, the
/// system-wide install folders the common JDK vendors use, and `java` on PATH.
///
/// The *smallest sufficient* runtime wins rather than the first that clears the
/// bar. Minecraft 1.21.1 asks for 21; handing it 25 works today and breaks the
/// moment a library stops accepting a newer class file, while handing a 21
/// request a 21 is what Mojang itself tested.
pub fn find_java(game_dir: &Path, major: Option<u32>) -> Option<PathBuf> {
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<(PathBuf, u32), PathBuf>>> = OnceLock::new();
    let want = major.unwrap_or(8);
    let key = (game_dir.to_path_buf(), want);
    if let Ok(cache) = CACHE.get_or_init(Default::default).lock() {
        if let Some(path) = cache.get(&key).filter(|p| p.is_file()) {
            return Some(path.clone());
        }
    }
    let mut candidates = BTreeSet::new();
    for root in runtime_roots(game_dir) {
        candidates.extend(java_binaries_in(&root));
    }
    if let Some(path) = std::env::var_os("PATH") {
        let exe = if cfg!(windows) { "java.exe" } else { "java" };
        candidates.extend(
            std::env::split_paths(&path)
                .map(|p| p.join(exe))
                .filter(|p| p.is_file()),
        );
    }
    let mut best: Option<(u32, PathBuf)> = None;
    for candidate in candidates {
        let Some(found) = java_major_version(&candidate) else {
            continue;
        };
        // Older mod loaders are not generally compatible with arbitrary newer JREs.
        if !java_compatible(found, want) {
            continue;
        }
        if best.as_ref().is_none_or(|(current, _)| found < *current) {
            best = Some((found, candidate));
        }
        if found == want {
            break;
        }
    }
    let path = best.map(|(_, path)| path)?;
    if let Ok(mut cache) = CACHE.get_or_init(Default::default).lock() {
        if cache.len() >= 16 {
            cache.clear();
        }
        cache.insert(key, path.clone());
    }
    Some(path)
}

fn java_compatible(found: u32, wanted: u32) -> bool {
    if wanted <= 17 {
        found == wanted
    } else {
        found >= wanted
    }
}

/// Every folder worth walking in search of a `bin/java`.
fn runtime_roots(game_dir: &Path) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = vec![game_dir.join("runtime")];
    // Mojang's bundled runtimes live beside the real install, not the store.
    if let Some(mc) = crate::version::MinecraftDir::detect() {
        roots.push(mc.root.join("runtime"));
    }
    // A JDK the user installed next to this workspace.
    if let Some(parent) = game_dir.parent() {
        for name in ["jdk-25", "jdk-21", "jdk-17"] {
            roots.push(parent.join("tools").join(name));
        }
    }
    if let Some(home) = std::env::var("JAVA_HOME").ok().filter(|v| !v.is_empty()) {
        roots.push(PathBuf::from(home));
    }
    if cfg!(windows) {
        for program_files in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
            if let Some(dir) = std::env::var(program_files).ok().filter(|v| !v.is_empty()) {
                let base = PathBuf::from(dir);
                for vendor in [
                    "Java",
                    "Microsoft",
                    "Eclipse Adoptium",
                    "Adoptium",
                    "Zulu",
                    "Amazon Corretto",
                    "BellSoft",
                    ".jdks",
                ] {
                    roots.push(base.join(vendor));
                }
            }
        }
    } else if cfg!(target_os = "macos") {
        roots.push(PathBuf::from("/Library/Java/JavaVirtualMachines"));
        if let Some(home) = dirs::home_dir() {
            roots.push(home.join("Library/Java/JavaVirtualMachines"));
        }
    } else {
        for dir in ["/usr/lib/jvm", "/usr/java", "/opt/java"] {
            roots.push(PathBuf::from(dir));
        }
    }
    roots
}

/// `java` binaries at, or one level under, a root — which covers both
/// `<root>/bin/java` and Mojang's `<root>/java-runtime-delta/windows/<name>/bin/java`.
fn java_binaries_in(root: &Path) -> Vec<PathBuf> {
    const EXE: &str = if cfg!(windows) { "java.exe" } else { "java" };
    let mut out = Vec::new();
    let direct = root.join("bin").join(EXE);
    if direct.is_file() {
        out.push(direct);
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return out;
    };
    for entry in entries.flatten() {
        let base = entry.path();
        if !base.is_dir() {
            continue;
        }
        let nested = base.join("bin").join(EXE);
        if nested.is_file() {
            out.push(nested);
            continue;
        }
        // Mojang's layout nests by OS then by component name.
        for extra in ["windows", "mac", "linux"] {
            let deeper = base.join(extra);
            if !deeper.is_dir() {
                continue;
            }
            if let Ok(vendors) = std::fs::read_dir(&deeper) {
                for vendor in vendors.flatten() {
                    let candidate = vendor.path().join("bin").join(EXE);
                    if candidate.is_file() {
                        out.push(candidate);
                    }
                }
            }
        }
    }
    out
}

fn java_major_version(java: &Path) -> Option<u32> {
    if !java.is_file() {
        return None;
    }
    // Vendor JREs contain a tiny release file: avoid spawning every installed
    // Java runtime just to populate a picker or launch the same profile again.
    if let Some(home) = java.parent().and_then(Path::parent) {
        if let Ok(text) = std::fs::read_to_string(home.join("release")) {
            if let Some(version) = text
                .lines()
                .find_map(|line| line.strip_prefix("JAVA_VERSION="))
            {
                if let Some(major) = parse_java_major(version.trim_matches('"')) {
                    return Some(major);
                }
            }
        }
    }
    let mut command = Command::new(java);
    command.arg("-version");
    hide_console(&mut command);
    let out = command.output().ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    text.lines()
        .find_map(|line| line.split('"').nth(1).and_then(parse_java_major))
}

fn parse_java_major(version: &str) -> Option<u32> {
    let mut parts = version.split(['.', '-', '_', '+']);
    match parts.next()?.parse::<u32>().ok()? {
        1 => parts.next()?.parse().ok(),
        major => Some(major),
    }
}

fn hide_console(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// Unpack native jars into a per-version directory, honouring `extract.exclude`.
pub fn prepare_natives(version: &ResolvedVersion, target: &Path) -> Result<(), LaunchError> {
    use sha1::{Digest, Sha1};
    use std::io::Read;
    let fail = |error: std::io::Error| LaunchError::Natives(error.to_string());
    crate::instances::reject_links(target).map_err(LaunchError::Natives)?;
    std::fs::create_dir_all(target).map_err(fail)?;
    let mut digest = Sha1::new();
    for (jar, exclude) in &version.natives {
        let meta = jar.metadata().map_err(fail)?;
        digest.update(jar.as_os_str().as_encoded_bytes());
        digest.update(meta.len().to_le_bytes());
        digest.update(format!("{:?}{exclude:?}", meta.modified().ok()).as_bytes());
    }
    let signature = format!("{:x}", digest.finalize());
    let stamp = target.join(".saturn-natives.json");
    if let Ok(raw) = std::fs::read_to_string(&stamp) {
        if let Ok((previous, files)) = serde_json::from_str::<(String, Vec<(String, u64)>)>(&raw) {
            if previous == signature
                && files.iter().all(|(name, size)| {
                    safe_native_name(name)
                        && crate::instances::reject_links(&target.join(name)).is_ok()
                        && target
                            .join(name)
                            .metadata()
                            .is_ok_and(|m| m.is_file() && m.len() == *size)
                })
            {
                return Ok(());
            }
        }
    }
    let mut files = Vec::new();
    for (jar, exclude) in &version.natives {
        let file = std::fs::File::open(jar).map_err(fail)?;
        let mut archive =
            zip::ZipArchive::new(file).map_err(|e| LaunchError::Natives(e.to_string()))?;
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| LaunchError::Natives(e.to_string()))?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().to_owned();
            if exclude.iter().any(|ex| {
                name == ex.trim_end_matches('/')
                    || name.starts_with(&format!("{}/", ex.trim_end_matches('/')))
            }) {
                continue;
            }
            if !safe_native_name(&name)
                || entry.enclosed_name().is_none()
                || entry
                    .unix_mode()
                    .is_some_and(|mode| mode & 0o170000 == 0o120000)
                || entry.size() > 128 * 1024 * 1024
            {
                return Err(LaunchError::Natives(format!(
                    "Unsafe native archive entry: {name}"
                )));
            }
            let out_path = target.join(&name);
            crate::instances::reject_links(&out_path).map_err(LaunchError::Natives)?;
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent).map_err(fail)?;
            }
            let size = entry.size();
            let mut out = std::fs::File::create(&out_path).map_err(fail)?;
            let copied = std::io::copy(&mut (&mut entry).take(size + 1), &mut out).map_err(fail)?;
            if copied != size {
                return Err(LaunchError::Natives(format!(
                    "Invalid native file size: {name}"
                )));
            }
            files.push((name, size));
        }
    }
    let record =
        serde_json::to_vec(&(signature, files)).map_err(|e| LaunchError::Natives(e.to_string()))?;
    std::fs::write(stamp, record).map_err(fail)
}

fn safe_native_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['\\', ':', '\0'])
        && !Path::new(name).is_absolute()
        && Path::new(name)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

/// Spawn the game. Returns the child so the caller can watch it exit.
pub fn launch(profile: &LaunchProfile, version: &ResolvedVersion) -> Result<Child, LaunchError> {
    launch_with(profile, version, crate::native::Output::Inherit)
}

pub fn launch_with(
    profile: &LaunchProfile,
    version: &ResolvedVersion,
    output: crate::native::Output,
) -> Result<Child, LaunchError> {
    launch_with_java(profile, version, output, None)
}

/// An explicit runtime overrides discovery without changing process-wide env.
pub fn launch_with_java(
    profile: &LaunchProfile,
    version: &ResolvedVersion,
    output: crate::native::Output,
    explicit: Option<&Path>,
) -> Result<Child, LaunchError> {
    if !version.missing.is_empty() {
        return Err(LaunchError::MissingFiles(version.missing.len()));
    }
    let java = if let Some(path) = explicit {
        let major = java_major_version(path).ok_or_else(|| {
            LaunchError::Runtime(format!(
                "Could not read the Java runtime at {}",
                path.display()
            ))
        })?;
        let wanted = version.java_major.unwrap_or(8);
        if !java_compatible(major, wanted) {
            return Err(LaunchError::Runtime(format!(
                "This version needs Java {wanted}; the selected runtime is Java {major}."
            )));
        }
        path.to_path_buf()
    } else {
        find_java(&profile.game_dir, version.java_major).ok_or_else(|| {
            LaunchError::Runtime(format!(
                "Java {} was not found. Set a compatible Java executable in Settings.",
                version.java_major.unwrap_or(8)
            ))
        })?
    };
    prepare_natives(version, &profile.natives_dir)?;
    let args = build_command(profile, version);
    let (stdout, stderr) = match output {
        crate::native::Output::Inherit => (Stdio::inherit(), Stdio::inherit()),
        crate::native::Output::Pipe => (Stdio::piped(), Stdio::piped()),
    };
    let mut command = Command::new(java);
    command
        .args(&args)
        .current_dir(&profile.game_dir)
        .stdout(stdout)
        .stderr(stderr);
    if output == crate::native::Output::Pipe {
        hide_console(&mut command);
    }
    command
        .spawn()
        .map_err(|e| LaunchError::Spawn(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::version::Arguments;

    #[test]
    fn substitutes_known_keys() {
        let mut vars = HashMap::new();
        vars.insert("auth_player_name", "Waffy".to_string());
        assert_eq!(
            substitute("--username ${auth_player_name}", &vars),
            "--username Waffy"
        );
    }

    #[test]
    fn leaves_unknown_keys() {
        let vars = HashMap::new();
        assert_eq!(substitute("${nope}", &vars), "${nope}");
    }

    fn profile(demo: bool) -> LaunchProfile {
        LaunchProfile {
            username: "Waffy".into(),
            version_id: "1.21.1".into(),
            game_dir: PathBuf::from("/mc"),
            assets_dir: PathBuf::from("/mc/assets"),
            asset_index: "5".into(),
            classpath: vec![PathBuf::from("/mc/client.jar")],
            natives_dir: PathBuf::from("/mc/versions/1.21.1/natives"),
            server: None,
            memory_mb: 2048,
            width: 1280,
            height: 720,
            demo,
            user_type: "legacy".into(),
            access_token: "0".into(),
            extra_jvm_args: Vec::new(),
        }
    }

    fn version(game: Vec<serde_json::Value>) -> ResolvedVersion {
        ResolvedVersion {
            id: "1.21.1".into(),
            main_class: "net.minecraft.client.main.Main".into(),
            libraries: vec![],
            arguments: Arguments {
                game,
                jvm: vec!["-cp".into(), "${classpath}".into()],
            },
            legacy_arguments: None,
            asset_index_id: "5".into(),
            version_type: "release".into(),
            java_major: Some(21),
            loader: crate::version::Loader::Vanilla,
            game_version: "1.21.1".into(),
            classpath: vec![PathBuf::from("/mc/client.jar")],
            natives: vec![],
            client_jar: PathBuf::from("/mc/client.jar"),
            missing: vec![],
        }
    }

    fn demo() -> serde_json::Value {
        serde_json::json!({
            "rules": [{"action": "allow", "features": {"is_demo_user": true}}],
            "value": "--demo"
        })
    }

    // Straight from a real 1.21.1 profile. The old rule matcher ignored
    // `features`, matched this, and put the game into demo mode on every launch.
    #[test]
    fn demo_gate_stays_closed() {
        let args = build_command(&profile(false), &version(vec![demo()]));
        assert!(!args.iter().any(|a| a == "--demo"), "got {args:?}");
    }

    #[test]
    fn demo_gate_opens_when_asked() {
        let args = build_command(&profile(true), &version(vec![demo()]));
        assert_eq!(args.iter().filter(|a| a.as_str() == "--demo").count(), 1);
    }

    #[test]
    fn custom_resolution_gate_follows_the_profile() {
        let group = serde_json::json!({
            "rules": [{"action": "allow", "features": {"has_custom_resolution": true}}],
            "value": ["--width", "${resolution_width}", "--height", "${resolution_height}"]
        });
        let args = build_command(&profile(false), &version(vec![group]));
        assert!(args.iter().any(|a| a == "--width"), "got {args:?}");
    }

    // Quick play is never switched on, so its group must not reach the JVM —
    // not even as an unsubstituted `${quickPlayPath}`.
    #[test]
    fn unresolved_gated_groups_are_dropped() {
        let group = serde_json::json!({
            "rules": [{"action": "allow", "features": {"has_quick_plays_support": true}}],
            "value": ["--quickPlayPath", "${quickPlayPath}"]
        });
        let args = build_command(&profile(false), &version(vec![group]));
        assert!(
            !args
                .iter()
                .any(|a| a.contains("quickPlay") || a.contains("${")),
            "got {args:?}"
        );
    }

    #[test]
    fn server_auto_connect() {
        let mut p = profile(false);
        p.server = Some("10.0.0.5:25565".into());
        let args = build_command(&p, &version(vec![]));
        let i = args
            .iter()
            .position(|a| a == "--server")
            .expect("no --server");
        assert_eq!(args[i + 1], "10.0.0.5");
        assert_eq!(args[i + 3], "25565");
    }

    #[test]
    fn heap_starts_small_and_respects_explicit_args() {
        let mut p = profile(false);
        p.memory_mb = 8192;
        let args = build_command(&p, &version(vec![]));
        assert!(args.contains(&"-Xms512M".to_string()));
        assert!(args.contains(&"-XX:+UseG1GC".to_string()));
        p.extra_jvm_args = vec!["-Xmx3G".into(), "-Xms256M".into()];
        let args = build_command(&p, &version(vec![]));
        assert_eq!(args.iter().filter(|a| a.starts_with("-Xmx")).count(), 1);
        assert_eq!(args.iter().filter(|a| a.starts_with("-Xms")).count(), 1);
    }

    #[test]
    fn explicit_xx_flags_replace_the_tuning_defaults() {
        let mut p = profile(false);
        p.extra_jvm_args = vec!["-XX:+UseZGC".into()];
        let args = build_command(&p, &version(vec![]));
        assert!(args.contains(&"-XX:+UseZGC".to_string()));
        assert!(!args.iter().any(|a| a == "-XX:+UseG1GC"));
        assert!(args.iter().filter(|a| a.starts_with("-XX:")).count() == 1);
    }

    #[test]
    fn java_versions_and_native_paths_are_strict() {
        assert_eq!(parse_java_major("1.8.0_402"), Some(8));
        assert_eq!(parse_java_major("21.0.2+13"), Some(21));
        assert!(!java_compatible(21, 8));
        assert!(java_compatible(21, 21));
        for name in ["../x.dll", "C:/x.dll", "a\\b.dll", "/x.dll"] {
            assert!(!safe_native_name(name));
        }
        assert!(safe_native_name("org/lwjgl/x.dll"));
    }
}

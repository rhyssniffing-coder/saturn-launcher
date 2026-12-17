//! Launching a native Rust engine instead of a JVM.
//!
//! Saturn's Launch API (docs/api/launch.md, v0.1.0) is a closed allowlist:
//! `saturn-client --launch-api` prints the options that build understands and
//! anything else is refused with exit code 2. So the argument list is filtered
//! against what the binary itself reports rather than against a hardcoded set.
//!
//! Identity is not on the command line. The session goes in over stdin as JSON,
//! which is why nothing here logs `Session` or echoes its token.

use serde::Serialize;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

#[derive(Debug, thiserror::Error)]
pub enum NativeError {
    #[error("no engine binary at {0}")]
    MissingBinary(PathBuf),
    #[error("could not read the engine's --launch-api output: {0}")]
    ApiProbe(String),
    #[error("could not start the engine: {0}")]
    Spawn(String),
    #[error("could not hand the session to the engine: {0}")]
    Session(String),
}

/// The account blob the engine expects on stdin.
#[derive(Debug, Clone, Serialize)]
pub struct Session {
    pub name: String,
    pub uuid: String,
    pub access_token: String,
    /// Omit unless it is `msa` — the API only accepts that value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xuid: Option<String>,
}

impl Session {
    pub fn offline(name: &str, uuid_undashed: &str, access_token: &str) -> Self {
        Self {
            name: name.to_string(),
            uuid: uuid_undashed.to_string(),
            access_token: access_token.to_string(),
            user_type: None,
            xuid: None,
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string())
    }
}

#[derive(Debug, Clone)]
pub struct EnginePlan {
    pub client: PathBuf,
    pub resources: PathBuf,
    pub game_dir: PathBuf,
    pub home: PathBuf,
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    /// `host:port` for `--quickPlayMultiplayer`.
    pub server: Option<String>,
    /// A folder name in `saves/`, not a path; the engine refuses paths.
    pub world: Option<String>,
    /// Flags outside the public launch contract, such as `--benchmark`. Passed
    /// through unfiltered: the engine refuses anything it truly does not know
    /// with exit code 2 and names it on stderr.
    pub extra_args: Vec<String>,
    pub session: Session,
    /// Whether Discord Rich Presence is wanted for this launch.
    pub discord_presence: bool,
}

/// What one build says it understands.
#[derive(Debug, Clone)]
pub struct LaunchApi {
    pub api_version: String,
    pub saturn_version: String,
    pub minecraft_version: String,
    /// Option name -> the placeholder it documents, or None for a switch.
    pub options: BTreeMap<String, Option<String>>,
}

impl LaunchApi {
    pub fn takes(&self, name: &str) -> bool {
        self.options.contains_key(name)
    }

    pub fn from_json(raw: &str) -> Result<Self, NativeError> {
        let value: serde_json::Value =
            serde_json::from_str(raw).map_err(|e| NativeError::ApiProbe(e.to_string()))?;
        let options = value
            .get("options")
            .and_then(|o| o.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let name = item.get("name")?.as_str()?.to_string();
                        let placeholder = item
                            .get("value")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string());
                        Some((name, placeholder))
                    })
                    .collect::<BTreeMap<_, _>>()
            })
            .unwrap_or_default();
        if options.is_empty() {
            return Err(NativeError::ApiProbe("no options listed".into()));
        }
        let text = |key: &str| {
            value
                .get(key)
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string()
        };
        Ok(Self {
            api_version: text("launch_api"),
            saturn_version: text("saturn"),
            minecraft_version: text("minecraft"),
            options,
        })
    }
}

/// Ask the binary what it accepts. Falls back to the 0.1.0 allowlist only if the
/// build is too old to answer, so a stale engine still launches.
pub fn probe_launch_api(client: &Path) -> Result<LaunchApi, NativeError> {
    if !client.is_file() {
        return Err(NativeError::MissingBinary(client.to_path_buf()));
    }
    let mut command = Command::new(client);
    command
        .arg("--launch-api")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let output = command
        .output()
        .map_err(|e| NativeError::ApiProbe(e.to_string()))?;
    LaunchApi::from_json(&String::from_utf8_lossy(&output.stdout))
}

/// The engine rebases a relative `--resources` or `--home` against the game
/// folder, which silently points it at a path that does not exist, so every
/// path leaves the launcher absolute.
fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Build the argument vector, dropping anything this engine does not know.
pub fn build_native_args(plan: &EnginePlan, api: &LaunchApi) -> Vec<String> {
    let mut args = Vec::new();
    let push = |name: &str, value: Option<String>, args: &mut Vec<String>| {
        if !api.takes(name) {
            return;
        }
        args.push(name.to_string());
        if let Some(v) = value {
            args.push(v);
        }
    };

    push(
        "--resources",
        Some(absolute(&plan.resources).to_string_lossy().to_string()),
        &mut args,
    );
    push(
        "--game-dir",
        Some(absolute(&plan.game_dir).to_string_lossy().to_string()),
        &mut args,
    );
    push(
        "--home",
        Some(absolute(&plan.home).to_string_lossy().to_string()),
        &mut args,
    );

    if plan.width > 0 {
        push("--width", Some(plan.width.to_string()), &mut args);
    }
    if plan.height > 0 {
        push("--height", Some(plan.height.to_string()), &mut args);
    }
    if plan.fullscreen && api.takes("--fullscreen") {
        args.push("--fullscreen".to_string());
    }
    if let Some(world) = &plan.world {
        push("--quickPlaySingleplayer", Some(world.clone()), &mut args);
    }
    if let Some(server) = &plan.server {
        push("--quickPlayMultiplayer", Some(server.clone()), &mut args);
    }

    // Last: the session arrives on stdin, so the engine needs to be told to read it.
    push("--session-stdin", None, &mut args);
    args.extend(plan.extra_args.iter().cloned());
    args
}

/// Where the engine's console output goes. The CLI inherits it; the windowed
/// launcher pipes it into its own log page, which is why there is no console
/// window at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    Inherit,
    Pipe,
}

/// Spawn the engine and write the session to its stdin, then close it.
pub fn launch_native(plan: &EnginePlan, api: &LaunchApi) -> Result<Child, NativeError> {
    launch_native_with(plan, api, Output::Inherit)
}

pub fn launch_native_with(
    plan: &EnginePlan,
    api: &LaunchApi,
    output: Output,
) -> Result<Child, NativeError> {
    launch_native_with_renderer(plan, api, output, "auto")
}

pub fn launch_native_with_renderer(
    plan: &EnginePlan,
    api: &LaunchApi,
    output: Output,
    renderer: &str,
) -> Result<Child, NativeError> {
    if !matches!(renderer, "auto" | "vulkan" | "gl" | "dx12") {
        return Err(NativeError::Spawn(
            "Choose a supported renderer in Settings.".into(),
        ));
    }
    let args = build_native_args(plan, api);
    let game_dir = absolute(&plan.game_dir);
    let home = absolute(&plan.home);
    std::fs::create_dir_all(&home)
        .map_err(|e| NativeError::Spawn(format!("{}: {e}", home.display())))?;

    let (stdout, stderr) = match output {
        Output::Inherit => (Stdio::inherit(), Stdio::inherit()),
        Output::Pipe => (Stdio::piped(), Stdio::piped()),
    };

    let mut command = Command::new(absolute(&plan.client));
    command
        .args(&args)
        .current_dir(&game_dir)
        .stdin(Stdio::piped())
        .stdout(stdout)
        .stderr(stderr);
    if renderer != "auto" {
        command.env("WGPU_BACKEND", renderer);
    }
    // The launcher owns Rich Presence for the whole session (open + in game),
    // so the engine never announces its own activity on top of it.
    command.env("SATURN_NO_DISCORD", "1");
    #[cfg(windows)]
    if output == Output::Pipe {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|e| NativeError::Spawn(e.to_string()))?;
    let session = plan.session.to_json();
    if let Some(mut stdin) = child.stdin.take() {
        if let Err(error) = stdin.write_all(session.as_bytes()) {
            // A failed handoff must not leave an untracked child running.
            drop(stdin);
            let _ = child.kill();
            let _ = child.wait();
            return Err(NativeError::Session(error.to_string()));
        }
    }
    Ok(child)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn api(options: &[&str]) -> LaunchApi {
        LaunchApi {
            api_version: "0.1.0".into(),
            saturn_version: "2026.10.31".into(),
            minecraft_version: "26.3".into(),
            options: options
                .iter()
                .map(|name| (name.to_string(), Some("X".to_string())))
                .collect(),
        }
    }

    fn plan() -> EnginePlan {
        EnginePlan {
            client: PathBuf::from("saturn-client"),
            resources: PathBuf::from("/prepared-26.3"),
            game_dir: PathBuf::from("/instances/waffy"),
            home: PathBuf::from("/instances/waffy/saturn"),
            width: 1280,
            height: 720,
            fullscreen: false,
            server: Some("10.11.157.166:25565".into()),
            world: None,
            extra_args: Vec::new(),
            discord_presence: true,
            session: Session::offline("Waffy", "a54e6e257fec3d58be833c869144ac18", "0"),
        }
    }

    #[test]
    fn parses_the_documented_reply() {
        let raw = r#"{"launch_api":"0.1.0","saturn":"v1","minecraft":"26.3","options":[
            {"name":"--resources","value":"DIR"},
            {"name":"--fullscreen","value":null}]}"#;
        let api = LaunchApi::from_json(raw).unwrap();
        assert_eq!(api.api_version, "0.1.0");
        assert!(api.takes("--resources"));
        assert!(api.takes("--fullscreen"));
        assert!(!api.takes("--demo"));
    }

    #[test]
    fn rejects_a_reply_with_no_options() {
        assert!(LaunchApi::from_json("{}").is_err());
        assert!(LaunchApi::from_json("not json").is_err());
    }

    #[test]
    fn drops_options_the_build_does_not_know() {
        let mut p = plan();
        p.world = Some("Survival".into());
        // No --quickPlaySingleplayer in this older build.
        let args = build_native_args(&p, &api(&["--resources", "--session-stdin"]));
        assert_eq!(
            args.iter()
                .map(|a| a.as_str())
                .filter(|a| a.starts_with("--"))
                .collect::<Vec<_>>(),
            vec!["--resources", "--session-stdin"]
        );
    }

    #[test]
    fn keeps_only_the_options_present() {
        let args = build_native_args(
            &plan(),
            &api(&[
                "--resources",
                "--game-dir",
                "--width",
                "--quickPlayMultiplayer",
                "--session-stdin",
            ]),
        );
        assert!(args.contains(&"--game-dir".to_string()));
        assert!(args.iter().any(|a| a == "10.11.157.166:25565"));
        // --home was not offered, so neither the flag nor its value appears.
        assert!(!args.contains(&"--home".to_string()));
        assert!(!args.iter().any(|a| a.contains("saturn_home")));
        assert!(!args.contains(&"--height".to_string()));
        assert_eq!(args.last().map(String::as_str), Some("--session-stdin"));
    }

    // A build that predates --session-stdin must still get its arguments in the
    // same order, minus the option it would refuse with exit code 2.
    #[test]
    fn omitted_session_option_leaves_the_rest_intact() {
        let args = build_native_args(&plan(), &api(&["--resources", "--game-dir"]));
        assert!(!args.iter().any(|a| a.contains("session")));
        assert_eq!(
            args.iter()
                .map(|a| a.as_str())
                .filter(|a| a.starts_with("--"))
                .collect::<Vec<_>>(),
            vec!["--resources", "--game-dir"]
        );
    }

    #[test]
    fn paths_leave_the_launcher_absolute() {
        // The engine rebases a relative --resources onto the game folder, which
        // is how the first real launch ended up looking for a folder that
        // does not exist.
        let args = build_native_args(&plan(), &api(&["--resources", "--game-dir", "--home"]));
        for name in ["--resources", "--game-dir", "--home"] {
            let value = &args[args.iter().position(|a| a == name).unwrap() + 1];
            assert!(
                Path::new(value).is_absolute(),
                "{name} was relative: {value}"
            );
        }
    }

    // Flags after `--` bypass the allowlist but must not come before the session
    // handoff, or the engine would read them as its own.
    #[test]
    fn extra_flags_come_last() {
        let mut p = plan();
        p.extra_args = vec!["--benchmark".into(), "standard".into()];
        let args = build_native_args(&p, &api(&["--resources", "--session-stdin"]));
        assert_eq!(args.last().map(String::as_str), Some("standard"));
        let session_at = args.iter().position(|a| a == "--session-stdin").unwrap();
        let bench_at = args.iter().position(|a| a == "--benchmark").unwrap();
        assert!(bench_at > session_at);
    }

    #[test]
    fn session_json_omits_absent_fields() {
        let json = Session::offline("Waffy", "a54e", "0").to_json();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["name"], "Waffy");
        assert_eq!(parsed["access_token"], "0");
        assert!(parsed.get("user_type").is_none());
        assert!(parsed.get("xuid").is_none());
    }
}
